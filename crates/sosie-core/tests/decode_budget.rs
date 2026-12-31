mod common;

use base64::{prelude::BASE64_STANDARD as BASE64, Engine as _};
use common::read;
use sosie_core::github::markdown::Options;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{render_markdown, WarningCode};
use sosie_core::limits::Limits;
use sosie_core::paint::decode_image;
use sosie_core::{Fonts, Theme};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static LIVE: Cell<i64> = const { Cell::new(0) };
    static PEAK: Cell<i64> = const { Cell::new(0) };
}

fn track(delta: i64) {
    let _ = LIVE.try_with(|live| {
        live.set(live.get() + delta);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(live.get())));
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            track(layout.size() as i64);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            track(layout.size() as i64);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        track(-(layout.size() as i64));
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            track(new_size as i64 - layout.size() as i64);
        }
        p
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn png(
    w: u32,
    h: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    data: &[u8],
    exif: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(color);
    enc.set_depth(depth);
    let mut writer = enc.write_header().unwrap();
    if let Some(exif) = exif {
        writer
            .write_chunk(png::chunk::ChunkType(*b"eXIf"), exif)
            .unwrap();
    }
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

fn noise(len: usize) -> Vec<u8> {
    let mut x: u32 = 0x9e37_79b9;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn decodes_within(name: &str, bytes: &[u8], max: u64) -> bool {
    let limits = Limits {
        max_decoded_bytes: max,
        ..Limits::default()
    };
    LIVE.with(|l| l.set(0));
    PEAK.with(|p| p.set(0));
    let ok = decode_image(bytes, &limits).is_ok();
    let peak = PEAK.with(Cell::get);
    assert!(
        peak <= max as i64,
        "{name}: peak {peak} bytes exceeds the budget of {max} bytes (decoded: {ok})"
    );
    ok
}

#[test]
fn a_png_decode_never_allocates_past_its_budget() {
    let cases = [
        (
            "zeros 512 rgba",
            png(
                512,
                512,
                png::ColorType::Rgba,
                png::BitDepth::Eight,
                &vec![0; 512 * 512 * 4],
                None,
            ),
        ),
        (
            "noise 512 rgba",
            png(
                512,
                512,
                png::ColorType::Rgba,
                png::BitDepth::Eight,
                &noise(512 * 512 * 4),
                None,
            ),
        ),
        (
            "noise 3000x40 rgb16",
            png(
                3000,
                40,
                png::ColorType::Rgb,
                png::BitDepth::Sixteen,
                &noise(3000 * 40 * 6),
                None,
            ),
        ),
        (
            "noise 1x4000 gray",
            png(
                1,
                4000,
                png::ColorType::Grayscale,
                png::BitDepth::Eight,
                &noise(4000),
                None,
            ),
        ),
        (
            "1x1 rgba with 2 MiB exif",
            png(
                1,
                1,
                png::ColorType::Rgba,
                png::BitDepth::Eight,
                &[1, 2, 3, 4],
                Some(&vec![0; 2 << 20]),
            ),
        ),
    ];
    for (name, bytes) in cases {
        let (mut low, mut high) = (0u64, 64 << 20);
        assert!(
            decodes_within(name, &bytes, high),
            "{name}: fails at {high} bytes"
        );
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if decodes_within(name, &bytes, mid) {
                high = mid;
            } else {
                low = mid;
            }
        }
        for max in [64 << 10, high / 2, high - 1, high, high + 4096] {
            decodes_within(name, &bytes, max);
        }
        println!("{name}: smallest budget {high} bytes");
    }
}

#[test]
fn an_oversized_svg_is_rejected_before_its_shapes_are_built() {
    let fonts = Fonts::new();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20000" height="20">{}</svg>"#,
        "<g/>".repeat(20_000)
    );
    let url = "https://camo.githubusercontent.com/large";
    let html = format!(r#"<p dir="auto"><img src="{url}" alt=""></p>"#);
    let opts = Options {
        media: Media::new([(url.to_string(), Fetched::Loaded(svg.into_bytes().into()))]),
        ..Options::new(800.0, Theme::Light)
    };
    LIVE.with(|l| l.set(0));
    PEAK.with(|p| p.set(0));
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    let peak = PEAK.with(Cell::get);
    assert!(out
        .report
        .warnings
        .iter()
        .any(|w| w.code == WarningCode::MissingMedia));
    assert!(peak < 3 << 19, "peak {peak} bytes");
}

fn peak_of_a_text(fonts: &Fonts, text: &str) -> (bool, i64) {
    let swarm = BASE64.encode(read("tests/fixtures/svg/swarm.ttf"));
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><style>@font-face{{font-family:Swarm;src:url(data:font/ttf;base64,{swarm})}}</style><path id="p" d="M0 9H40"/>{text}</svg>"#
    );
    let url = "https://camo.githubusercontent.com/text";
    let html = format!(r#"<p dir="auto"><img src="{url}" alt=""></p>"#);
    let opts = Options {
        media: Media::new([(url.to_string(), Fetched::Loaded(svg.into_bytes().into()))]),
        ..Options::new(800.0, Theme::Light)
    };
    LIVE.with(|l| l.set(0));
    PEAK.with(|p| p.set(0));
    let out = render_markdown(fonts, &html, &opts).unwrap();
    let peak = PEAK.with(Cell::get);
    let mut warnings = out.report.warnings.iter();
    (!warnings.any(|w| w.code == WarningCode::MissingMedia), peak)
}

type Texts = fn(usize) -> String;

#[test]
fn a_text_in_an_svg_counts_its_letters_before_it_keeps_them() {
    let fonts = Fonts::new();
    let texts: [(&str, Texts, usize); 7] = [
        (
            "letters",
            |n| format!("<text>{}</text>", "ab".repeat(n / 2)),
            200_000,
        ),
        (
            "words",
            |n| format!("<text>{}</text>", "a ".repeat(n / 2)),
            200_000,
        ),
        (
            "spans",
            |n| format!("<text>{}</text>", "<tspan>a</tspan>".repeat(n)),
            40_000,
        ),
        (
            "empty spans",
            |n| format!("<text>a{}</text>", "<tspan/>".repeat(n)),
            50_000,
        ),
        (
            "a path",
            |n| {
                format!(
                    r##"<text><textPath href="#p">{}</textPath></text>"##,
                    "a".repeat(n)
                )
            },
            200_000,
        ),
        (
            "a list of places",
            |n| format!(r#"<text x="{}">{}</text>"#, "1 ".repeat(n), "a".repeat(n)),
            190_000,
        ),
        (
            "a font with 256 glyphs for a letter",
            |n| format!(r#"<text font-family="Swarm">{}</text>"#, "a".repeat(n)),
            1_600,
        ),
    ];
    for (name, text, most) in texts {
        for (letters, fits) in [(most, true), (most * 3 / 2, false), (most * 10, false)] {
            let (drawn, peak) = peak_of_a_text(&fonts, &text(letters));
            println!("{name}, {letters}: {} KiB", peak >> 10);
            assert_eq!(drawn, fits, "{name}, {letters}");
            assert!(peak < 96 << 20, "{name}, {letters}: {peak} bytes");
        }
    }
}

const SCREENSHOT: (u32, u32) = (2880, 1800);

fn peak_of_screenshots(count: usize, exif: Option<&[u8]>) -> i64 {
    let (width, height) = SCREENSHOT;
    let pixels = vec![0x80; width as usize * height as usize * 3];
    let bytes = png(
        width,
        height,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &pixels,
        exif,
    );
    let url = |i: usize| format!("https://private-user-images.githubusercontent.com/{i}.png");
    let html: String = (0..count)
        .map(|i| {
            let url = url(i);
            format!(
                r#"<p><a href="{url}"><img src="{url}" alt="" style="max-width: 100%;"></a></p>"#
            )
        })
        .collect();
    let opts = Options {
        media: Media::new((0..count).map(|i| (url(i), Fetched::Loaded(bytes.clone().into())))),
        ..Options::new(800.0, Theme::Light)
    };
    let fonts = Fonts::new();
    LIVE.with(|l| l.set(0));
    PEAK.with(|p| p.set(0));
    let out = render_markdown(&fonts, &html, &opts).unwrap();
    let peak = PEAK.with(Cell::get);
    assert!(out.report.warnings.is_empty(), "{:?}", out.report.warnings);
    peak
}

#[test]
fn twenty_screenshots_are_scaled_without_their_whole_frames_in_memory() {
    let peak = peak_of_screenshots(20, None);
    let kept = 20 * 1600 * 1000 * 3;
    let frame = i64::from(SCREENSHOT.0) * i64::from(SCREENSHOT.1) * 3;
    assert!(peak < kept + frame / 4, "{peak} bytes for {kept} kept");
}

#[test]
fn turned_screenshots_are_scaled_with_one_frame_in_memory() {
    let turned = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let peak = peak_of_screenshots(4, Some(turned));
    let kept = 4 * 1600 * 2560 * 3;
    let frame = i64::from(SCREENSHOT.0) * i64::from(SCREENSHOT.1) * 4;
    assert!(peak < kept + frame / 4 * 5, "{peak} bytes for {kept} kept");
}
