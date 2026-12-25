mod common;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use common::recorded::read;
use sosie_core::github::Options;
use sosie_core::{encode, encode_png, rasterize, Fonts, Format, Pixmap, Theme};
use sosie_resolve::model::{Html, Image, MarkdownSurface, Origin};
use sosie_resolve::{draw, Resolved};

fn drawn(resolved: &Resolved, theme: Theme) -> Pixmap {
    let opts = Options::new(800.0, theme);
    let fonts = Fonts::new();
    let list = draw::layout(resolved, &fonts, &opts).unwrap().list;
    rasterize(&fonts, &list, opts.dpr, &opts.limits).unwrap()
}

fn size(pixmap: &Pixmap) -> usize {
    encode(pixmap, Format::Webp).unwrap().len()
}

fn sizes_without_and_with_prediction(pixmap: &Pixmap) -> [usize; 2] {
    [false, true].map(|pictures| {
        size(&Pixmap {
            pictures,
            ..pixmap.clone()
        })
    })
}

#[test]
fn a_review_without_pictures_gets_the_smaller_file() {
    let json = read("tests/fixtures/github/review/resolved/r5-across-deleted.json");
    let resolved = Resolved::parse(&json).unwrap();
    for theme in [Theme::Light, Theme::Dark] {
        let pixmap = drawn(&resolved, theme);
        let [without, with] = sizes_without_and_with_prediction(&pixmap);
        assert!(without < with, "{without} and {with} bytes");
        assert_eq!(size(&pixmap), without);
    }
}

#[test]
fn a_body_with_a_photo_gets_the_smaller_file() {
    let (width, height) = (320u32, 200u32);
    let photo = Pixmap {
        width,
        height,
        rgba: (0..width * height)
            .flat_map(|i| {
                let (x, y) = (i % width, i / width);
                let grain = (i.wrapping_mul(2_654_435_761) >> 29) as u8;
                [(x / 2) as u8 + grain, y as u8 + grain, 90 + grain, 255]
            })
            .collect(),
        pictures: true,
    };
    let html = r#"<p>before</p><p><img src="photo.png"></p>"#;
    let mut resolved = Resolved::Markdown(MarkdownSurface {
        page: None,
        now: None,
        body: Html {
            html: html.to_string(),
            origin: Origin::MarkdownEndpoint,
        },
        resolve: None,
        media: Default::default(),
    });
    resolved.images_mut().insert(
        "photo.png".into(),
        Image::Loaded {
            bytes: STANDARD.encode(encode_png(&photo)),
        },
    );
    let pixmap = drawn(&resolved, Theme::Light);
    let [without, with] = sizes_without_and_with_prediction(&pixmap);
    assert!(with < without, "{with} and {without} bytes");
    assert_eq!(size(&pixmap), with);
}
