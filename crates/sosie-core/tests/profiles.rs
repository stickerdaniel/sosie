mod common;

use base64::{prelude::BASE64_STANDARD as BASE64, Engine as _};
use common::{all_fonts, decode_png, read};
use sosie_core::github::markdown::Options;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::render_markdown;
use sosie_core::{decode_media, Item, Limits, Theme};
use std::borrow::Cow;

const SIDE: u32 = 16;
const SHOT: &str = "https://camo.githubusercontent.com/shot";

fn file(name: &str) -> Vec<u8> {
    read(&format!("tests/fixtures/images/profiles/{name}"))
}

fn pixels(image: &[u8]) -> Vec<u8> {
    let bitmap = decode_media(image, &Limits::default()).unwrap();
    bitmap.premultiplied
}

fn farthest(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

#[test]
fn an_image_with_a_profile_has_the_colors_of_chromium() {
    for (name, most) in [
        ("display.png", 1),
        ("curve.png", 1),
        ("parametric.png", 1),
        ("palette.png", 1),
        ("wide.png", 1),
        ("gray.png", 1),
        ("gray-rgb.png", 1),
        ("p3.webp", 1),
        ("p3.jpg", 1),
        ("srgb.png", 0),
        ("gamma.png", 1),
        ("usual-gamma.png", 0),
        ("primaries.png", 1),
        ("wide-gamma.png", 1),
        ("cicp-p3.png", 1),
        ("cicp-2020.png", 1),
        ("cicp-video.png", 1),
    ] {
        let chromium = file(&format!("{}-chromium.png", name.replace('.', "-")));
        let off = farthest(&pixels(&file(name)), &decode_png(&chromium).2);
        assert!(off <= most, "{name}: {off}");
    }
}

fn plain(icc: Option<&[u8]>, chunk: Option<&[u8]>) -> Vec<u8> {
    let chunks: Vec<_> = chunk.map(|data| (*b"iCCP", data)).into_iter().collect();
    with_chunks(icc, &chunks)
}

fn with_chunks(icc: Option<&[u8]>, chunks: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut info = png::Info::with_size(SIDE, SIDE);
    info.color_type = png::ColorType::Rgb;
    info.icc_profile = icc.map(Cow::from);
    let encoder = png::Encoder::with_info(&mut out, info).unwrap();
    let mut writer = encoder.write_header().unwrap();
    for (name, data) in chunks {
        let name = png::chunk::ChunkType(*name);
        writer.write_chunk(name, data).unwrap();
    }
    let color = |i: u32| [(i * 7 + 9) as u8, (255 - i * 3 % 256) as u8, i as u8];
    let data: Vec<u8> = (0..SIDE * SIDE).flat_map(color).collect();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    out
}

fn patched(icc: &[u8], at: usize, bytes: &[u8]) -> Vec<u8> {
    let mut icc = icc.to_vec();
    icc[at..at + bytes.len()].copy_from_slice(bytes);
    icc
}

fn number(icc: &[u8], at: usize) -> usize {
    u32::from_be_bytes(icc[at..at + 4].try_into().unwrap()) as usize
}

fn entry(icc: &[u8], name: &[u8; 4]) -> usize {
    let entries = (0..number(icc, 128)).map(|i| 132 + 12 * i);
    let mut found = entries.filter(|&at| icc[at..at + 4] == *name);
    found.next().unwrap()
}

#[test]
fn a_broken_profile_changes_nothing_as_in_chromium() {
    let p3 = file("p3.icc");
    let unchanged = pixels(&plain(None, None));
    assert!(farthest(&pixels(&plain(Some(&p3), None)), &unchanged) > 20);
    let green = number(&p3, entry(&p3, b"gTRC") + 4);
    let red = number(&p3, entry(&p3, b"rTRC") + 4);
    for (what, icc) in [
        ("cut", p3[..p3.len() - 40].to_vec()),
        ("only a header", patched(&p3[..130], 0, &[0, 0, 0, 130])),
        ("signature", patched(&p3, 36, b"none")),
        ("version 5", patched(&p3, 8, &[5])),
        ("white of D65", patched(&p3, 76, &[0, 1, 0x16, 0xc8])),
        ("space of the pixels", patched(&p3, 16, b"GRAY")),
        ("space between", patched(&p3, 20, b"Luv ")),
        ("count of the tags", patched(&p3, 128, &[255; 4])),
        (
            "place of a tag",
            patched(&p3, entry(&p3, b"junk") + 4, &[255; 4]),
        ),
        ("count of the points", patched(&p3, green + 8, &[255; 4])),
        ("kind of a curve", patched(&p3, red + 8, &[0, 9])),
        ("falling curve", patched(&p3, red + 16, &[255, 0, 0, 0])),
        ("no green", patched(&p3, entry(&p3, b"gXYZ"), b"none")),
    ] {
        assert!(pixels(&plain(Some(&icc), None)) == unchanged, "{what}");
    }
    let whole = plain(Some(&p3), None);
    let at = whole.windows(4).position(|w| w == b"iCCP").unwrap();
    let chunk = &whole[at + 4..at + 4 + number(&whole, at - 4)];
    let name = chunk.iter().position(|&b| b == 0).unwrap();
    assert!(pixels(&plain(None, Some(chunk))) != unchanged);
    for (what, chunk) in [
        ("empty", Vec::new()),
        ("no name", chunk[name..].to_vec()),
        ("another method", patched(chunk, name + 1, &[1])),
        ("cut", chunk[..chunk.len() / 2].to_vec()),
        ("checksum", patched(chunk, chunk.len() - 4, &[1, 2, 3, 4])),
    ] {
        assert!(pixels(&plain(None, Some(&chunk))) == unchanged, "{what}");
    }
}

#[test]
fn the_first_known_color_chunk_wins_as_in_chromium() {
    let p3 = file("p3.icc");
    let numbers = |values: &[u32]| -> Vec<u8> {
        let bytes = values.iter().flat_map(|v| v.to_be_bytes());
        bytes.collect()
    };
    let gamma = &numbers(&[100_000])[..];
    let points = &numbers(&[
        31_270, 32_900, 68_000, 32_000, 26_500, 69_000, 15_000, 6_000,
    ])[..];
    let flat = &numbers(&[
        31_270, 32_900, 30_000, 30_000, 30_000, 30_000, 30_000, 30_000,
    ])[..];
    let (gama, chrm, srgb, cicp) = (*b"gAMA", *b"cHRM", *b"sRGB", *b"cICP");
    let show = |icc, chunks: &[_]| pixels(&with_chunks(icc, chunks));
    let unchanged = show(None, &[]);
    let (linear, wide) = (show(None, &[(gama, gamma)]), show(Some(&p3), &[]));
    let screen = show(None, &[(cicp, &[12, 13, 0, 1])]);
    assert!(farthest(&linear, &unchanged) > 20 && farthest(&screen, &unchanged) > 20);
    for (what, icc, chunks, expected) in [
        (
            "cICP over ICC",
            Some(&p3[..]),
            &[(cicp, &[1, 13, 0, 1][..])][..],
            &unchanged,
        ),
        ("ICC over sRGB", Some(&p3), &[(srgb, &[0])], &wide),
        ("ICC over gAMA", Some(&p3), &[(gama, gamma)], &wide),
        (
            "sRGB over gAMA",
            None,
            &[(gama, gamma), (srgb, &[0])],
            &unchanged,
        ),
        (
            "unknown cICP",
            None,
            &[(cicp, &[2, 2, 0, 1]), (gama, gamma)],
            &linear,
        ),
        ("limited cICP", Some(&p3), &[(cicp, &[1, 13, 0, 0])], &wide),
        ("broken ICC", Some(&p3[..99]), &[(gama, gamma)], &linear),
        (
            "unknown sRGB",
            None,
            &[(srgb, &[9]), (gama, gamma)],
            &linear,
        ),
        ("gAMA of 0", None, &[(gama, &[0; 4])], &unchanged),
        ("cut gAMA", None, &[(gama, &[0, 1])], &unchanged),
        (
            "cut cHRM",
            None,
            &[(gama, gamma), (chrm, &points[..9])],
            &linear,
        ),
        ("cHRM alone", None, &[(chrm, points)], &unchanged),
        (
            "cHRM without an area",
            None,
            &[(gama, gamma), (chrm, flat)],
            &unchanged,
        ),
    ] {
        assert!(show(icc, chunks) == *expected, "{what}");
    }
}

fn warnings(image: Vec<u8>) -> Vec<String> {
    let opts = Options {
        media: Media::new([(SHOT.to_string(), Fetched::Loaded(image.into()))]),
        ..Options::new(800.0, Theme::Light)
    };
    let html = format!(r#"<p><a href="{SHOT}"><img src="{SHOT}" alt="shot"></a></p>"#);
    let out = render_markdown(&all_fonts(), &html, &opts).unwrap();
    let warnings = out.report.warnings.iter();
    warnings.map(|w| w.element.clone()).collect()
}

#[test]
fn only_the_first_profile_before_the_pixels_counts_as_in_chromium() {
    let p3 = file("p3.icc");
    let unchanged = plain(None, None);
    let converted = plain(Some(&p3), None);
    let chunk = |image: &[u8]| {
        let at = image.windows(4).position(|w| w == b"iCCP").unwrap();
        image[at + 4..at + 4 + number(image, at - 4)].to_vec()
    };
    let srgb = chunk(&file("srgb.png"));
    let twice = plain(Some(&p3), Some(&srgb));
    assert!(pixels(&twice) == pixels(&converted));
    let at = converted.windows(4).position(|w| w == b"iCCP").unwrap() - 4;
    let whole = &converted[at..at + 12 + number(&converted, at)];
    let (before, end) = unchanged.split_at(unchanged.len() - 12);
    assert!(pixels(&[before, whole, end].concat()) == pixels(&unchanged));
    assert!(pixels(&plain(None, Some(&srgb))) == pixels(&unchanged));
}

#[test]
fn the_profile_of_each_image_in_an_svg_counts() {
    let draw = |image: &[u8], uses: usize| {
        let data = BASE64.encode(image);
        let shape = r##"<use href="#p"/>"##.repeat(uses);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><image id="p" width="1" height="1" href="data:image/png;base64,{data}"/>{shape}</svg>"#
        );
        drawn(svg.into_bytes()).is_some()
    };
    let gamma = 100_000u32.to_be_bytes();
    let p3 = plain(Some(&file("p3.icc")), None);
    for image in [p3, with_chunks(None, &[(*b"gAMA", &gamma)])] {
        assert!(draw(&image, 300) && !draw(&image, 7_000));
    }
    assert!(draw(&plain(None, None), 7_000));
    let size = 1usize << 20;
    let mut large = patched(&file("p3.icc"), 0, &(size as u32).to_be_bytes());
    large.resize(size, 0);
    assert!(!draw(&plain(Some(&large), None), 1_000));
}

#[test]
fn a_rendered_image_has_the_colors_of_its_profile() {
    let image = plain(Some(&file("p3.icc")), None);
    assert!(drawn(image.clone()) == Some(pixels(&image)));
}

fn drawn(image: Vec<u8>) -> Option<Vec<u8>> {
    let opts = Options {
        dpr: 1.0,
        media: Media::new([(SHOT.to_string(), Fetched::Loaded(image.into()))]),
        ..Options::new(800.0, Theme::Light)
    };
    let html = format!(r#"<p><img src="{SHOT}" alt="shot"></p>"#);
    let out = render_markdown(&all_fonts(), &html, &opts).unwrap();
    out.list.items.iter().find_map(|i| match i {
        Item::Image { bitmap, .. } => Some(bitmap.premultiplied.clone()),
        _ => None,
    })
}

#[test]
fn a_profile_that_sosie_cannot_apply_adds_a_warning() {
    let p3 = file("p3.icc");
    let junk = entry(&p3, b"junk");
    let mut large = p3.clone();
    large.resize(2 << 20, 0);
    let size = (large.len() as u32).to_be_bytes();
    for (what, icc) in [
        ("tables", patched(&p3, junk, b"A2B0")),
        ("other tables", patched(&p3, junk, b"A2B1")),
        ("PQ", patched(&p3, junk, b"cicp")),
        ("large", patched(&large, 0, &size)),
    ] {
        let image = plain(Some(&icc), None);
        assert!(pixels(&image) == pixels(&plain(None, None)), "{what}");
        assert_eq!(warnings(image), ["img[color-profile]"], "{what}");
    }
    for codes in [[9, 16, 0, 1], [9, 18, 0, 1], [1, 8, 0, 1], [5, 13, 0, 1]] {
        let image = with_chunks(None, &[(*b"cICP", &codes)]);
        assert_eq!(warnings(image), ["img[color-profile]"], "{codes:?}");
    }
    let bytes = |name| warnings(file(name));
    for name in ["display.png", "p3.jpg", "p3.webp", "srgb.png"] {
        assert_eq!(bytes(name), [""; 0], "{name}");
    }
}
