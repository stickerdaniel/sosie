mod common;

use base64::{prelude::BASE64_STANDARD as BASE64, Engine as _};
use common::{all_fonts, json};
use cpu_time::ThreadTime;
use serde::Deserialize;
use sosie_core::github::markdown::Options;
use sosie_core::github::media::{Fetched, Media};
use sosie_core::github::{render_markdown, WarningCode};
use sosie_core::{rasterize, Fonts, Item, Theme};
use std::sync::Arc;
use std::time::Duration;

const NAMED: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30">"#;
const BOX: &str = r##"<rect x="2" y="2" width="36" height="26" fill="#0969da"/>"##;
const BLUE: [u8; 4] = [9, 105, 218, 255];

#[derive(Deserialize)]
struct Verdicts {
    broken: Vec<String>,
    drawn: Vec<(String, String)>,
}

struct Seen {
    pixel: Option<[u8; 4]>,
    size: (f32, f32),
    warnings: Vec<(WarningCode, String)>,
}

impl Seen {
    fn invalid(&self) -> Option<&str> {
        let found = self
            .warnings
            .iter()
            .find(|(code, _)| *code == WarningCode::InvalidSvg);
        found.map(|(_, element)| element.as_str())
    }
}

fn seen(fonts: &Fonts, img: &str, url: &str, svg: &[u8]) -> Seen {
    let html = format!("<p dir=\"auto\"><a target=\"_blank\" rel=\"noopener noreferrer nofollow\" href=\"{url}\"><img src=\"{url}\" {img} style=\"max-width: 100%;\"></a></p>");
    let opts = Options {
        dpr: 1.0,
        media: Media::new([(
            url.replace("&#27;", "\u{1b}"),
            Fetched::Loaded(Arc::from(svg)),
        )]),
        ..Options::new(800.0, Theme::Light)
    };
    let out = render_markdown(fonts, &html, &opts).unwrap_or_else(|e| panic!("{e}"));
    let warnings = out
        .report
        .warnings
        .iter()
        .map(|w| (w.code, w.element.clone()))
        .collect::<Vec<_>>();
    let rect = out.list.items.iter().find_map(|item| match item {
        Item::Image { rect, .. } => Some(*rect),
        _ => None,
    });
    let broken = warnings
        .iter()
        .any(|(code, _)| *code == WarningCode::MissingMedia);
    let pixel = rect.filter(|_| !broken).map(|rect| {
        let page = rasterize(fonts, &out.list, 1.0, &Default::default()).expect("raster");
        let (x, y) = (rect.x.round() as u32 + 10, rect.y.round() as u32 + 10);
        let at = ((y * page.width + x) * 4) as usize;
        page.rgba[at..at + 4].try_into().expect("four channels")
    });
    Seen {
        pixel,
        size: rect.map_or((0.0, 0.0), |rect| (rect.w, rect.h)),
        warnings,
    }
}

fn file(fonts: &Fonts, svg: &[u8]) -> Seen {
    seen(fonts, "alt=\"logo\"", "https://example.com/logo.svg", svg)
}

#[test]
fn an_svg_is_broken_where_chromium_cannot_read_it() {
    let fonts = all_fonts();
    let Verdicts { broken, drawn } = json("tests/fixtures/svg/xml.json");
    let mut wrong = Vec::new();
    for svg in &broken {
        let found = file(&fonts, svg.as_bytes());
        if found.pixel.is_some() {
            wrong.push(format!("drawn: {svg}"));
        }
    }
    for (svg, color) in &drawn {
        let found = file(&fonts, svg.as_bytes());
        let hex = found
            .pixel
            .map(|[r, g, b, _]| format!("#{r:02x}{g:02x}{b:02x}"));
        if hex.as_ref() != Some(color) || found.size != (40.0, 30.0) {
            wrong.push(format!("{hex:?}, not {color}: {svg} {:?}", found.warnings));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_svg_is_utf_8_or_has_a_mark_of_utf_16() {
    let fonts = all_fonts();
    let text =
        format!(r#"<?xml version="1.0" encoding="ISO-8859-1"?>{NAMED}{BOX}<title>ä</title></svg>"#);
    let wide = |mark: u16, unit: fn(u16) -> [u8; 2]| -> Vec<u8> {
        let units = std::iter::once(mark).chain(text.encode_utf16());
        units.flat_map(unit).collect()
    };
    let little = wide(0xfeff, u16::to_le_bytes);
    let big = wide(0xfeff, u16::to_be_bytes);
    for (name, bytes) in [
        ("UTF-8", text.clone().into_bytes()),
        ("UTF-16LE", little.clone()),
        ("UTF-16BE", big),
    ] {
        assert_eq!(file(&fonts, &bytes).pixel, Some(BLUE), "{name}");
    }
    let latin: Vec<u8> = text.chars().map(|c| c as u8).collect();
    let found = file(&fonts, &latin);
    assert_eq!(found.pixel, None);
    assert_eq!(
        found.invalid(),
        Some("logo.svg: a byte that is not UTF-8 at 1:171")
    );
    assert_eq!(file(&fonts, &little[2..]).pixel, None);
    assert_eq!(file(&fonts, &little[..little.len() - 1]).pixel, None);
}

#[test]
fn the_warning_has_the_file_and_the_place_of_the_error() {
    let fonts = all_fonts();
    let broken = format!("{NAMED}\n  <title>a&nbsp;b</title></svg>");
    let long = format!("{NAMED}<{}/></svg>", "é:".repeat(500));
    let camo = "https://camo.githubusercontent.com/0123456789012345678901234567890123456789012345678901234567890123/6874747073";
    let own = r#"data-canonical-src="https://img.example.com/a/badge.svg?token=secret#x""#;
    for (img, url, svg, element) in [
        (
            "",
            "https://example.com/docs/logo.svg?token=secret",
            broken.as_str(),
            "logo.svg: unknown entity reference 'nbsp' at 2:11",
        ),
        (
            own,
            camo,
            broken.as_str(),
            "badge.svg: unknown entity reference 'nbsp' at 2:11",
        ),
        (
            "",
            "https://example.com/",
            broken.as_str(),
            "svg: unknown entity reference 'nbsp' at 2:11",
        ),
        (
            "",
            "https://example.com/logo.svg",
            r#"<svg width="40" height="30"/>"#,
            r#"logo.svg: the root element has no xmlns="http://www.w3.org/2000/svg""#,
        ),
    ] {
        let found = seen(&fonts, img, url, svg.as_bytes());
        assert_eq!(found.invalid(), Some(element));
        assert_eq!(found.pixel, None);
    }
    let found = file(&fonts, long.as_bytes());
    let element = found.invalid().expect("a warning");
    assert!(element.chars().count() < 200, "{element}");
    let escape = format!("{NAMED}<title>\u{1b}[31m</title></svg>");
    let url = "https://example.com/&#27;[31m.svg";
    let html = seen(&fonts, "", url, escape.as_bytes());
    let element = html.invalid().expect("a warning");
    assert!(!element.contains(char::is_control), "{element:?}");
}

#[test]
fn an_svg_in_an_svg_is_xml_too() {
    let fonts = all_fonts();
    let around = |inner: &str| {
        let data = BASE64.encode(inner);
        format!(
            r#"{NAMED}<image width="40" height="30" href="data:image/svg+xml;base64,{data}"/></svg>"#
        )
    };
    let whole = file(&fonts, around(&format!("{NAMED}{BOX}</svg>")).as_bytes());
    assert_eq!((whole.pixel, whole.warnings), (Some(BLUE), Vec::new()));
    let cut = file(&fonts, around(&format!("{NAMED}{BOX}")).as_bytes());
    assert_ne!(cut.pixel, Some(BLUE));
}

fn numbered(count: usize, part: impl Fn(usize) -> String) -> String {
    (0..count).map(part).collect()
}

fn soon(fonts: &Fonts, name: &str, svg: &str) -> Seen {
    let start = ThreadTime::now();
    let found = file(fonts, svg.as_bytes());
    let spent = start.elapsed();
    assert!(spent < Duration::from_secs(5), "{name}: {spent:?}");
    found
}

#[test]
fn hostile_entities_end_soon() {
    let fonts = all_fonts();
    let doubled = |first: &str, body: &str| {
        let steps = numbered(8, |i| {
            format!("<!ENTITY e{} \"{}\">", i + 1, format!("&e{i};").repeat(10))
        });
        format!("<!DOCTYPE svg [<!ENTITY e0 \"{first}\">{steps}]>{NAMED}{body}{BOX}</svg>")
    };
    let copied = |entity: &str, copies: usize| {
        let body = "&e;".repeat(copies);
        format!("<!DOCTYPE svg [<!ENTITY e \"{entity}\">]>{NAMED}<title>{body}</title>{BOX}</svg>")
    };
    let quoted = |open: &str, close: &str| {
        let long = "x".repeat(20_000);
        let body = "&e;".repeat(20_000);
        format!("<!DOCTYPE svg [<!ENTITY e \"{long}\">{open}]>{NAMED}<title>{body}</title>{BOX}<!--{close}]>--></svg>")
    };
    let long_name = "n".repeat(1_000);
    let many = numbered(1_000, |i| format!("<!ENTITY {long_name}{i} 'x'>"));
    let looked_up = format!(
        "<!DOCTYPE svg [{many}<!ENTITY e \"{}\">]>{NAMED}<title>{}</title>{BOX}</svg>",
        format!("&{long_name}999;").repeat(250),
        "&e;".repeat(4_000)
    );
    for (first, body) in [("x", "<title>&e8;</title>"), ("<g/>", "&e8;")] {
        let found = soon(&fonts, first, &doubled(first, body));
        assert_eq!(found.pixel, None, "{first}");
    }
    for (name, svg) in [
        ("one long text", copied(&"x".repeat(20_000), 20_000)),
        ("many shapes", copied(&"<g/>".repeat(10_000), 1_000)),
        ("a quote in an element", quoted("<!ELEMENT a \">", "\"")),
        ("a quote in an instruction", quoted("<?a \"?>", "\"")),
        ("a quote in a comment", quoted("<!-- \" -->", "\"")),
        ("long names", looked_up),
        (
            "many entities",
            format!(
                "<!DOCTYPE svg [{}]>{NAMED}</svg>",
                numbered(50_000, |i| format!("<!ENTITY e{i} 'x'>"))
            ),
        ),
    ] {
        let found = soon(&fonts, name, &svg);
        assert_eq!((found.pixel, found.invalid()), (None, None), "{name}");
    }
}

#[test]
fn hostile_names_end_soon() {
    let fonts = all_fonts();
    let with = |tag: &str, attributes: &str| format!("{NAMED}<{tag}{attributes}/>{BOX}</svg>");
    let plain = numbered(30_000, |i| format!(" a{i}=''"));
    let long = "n".repeat(1_000);
    let long_names = numbered(9_000, |i| format!(" {long}{i:04}=''"));
    let spaces =
        |count: usize, uri: &str| numbered(count, |i| format!(" xmlns:p{i}='{uri}{i:04}'"));
    let alike = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"30\"{}>{}{BOX}</svg>",
        spaces(800, &"u".repeat(5_000)),
        format!("<g{}/>", numbered(800, |i| format!(" p{i}:a=''"))).repeat(500)
    );
    let bound = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"30\"{}>{}{BOX}</svg>",
        spaces(5_000, "u"),
        "<g/>".repeat(50_000)
    );
    for (name, svg) in [
        ("attributes", with("g", &plain)),
        ("attributes of a name with an accent", with("é", &plain)),
        ("attributes of a name with a line", with("_", &plain)),
        ("long attributes", with("g", &long_names)),
        ("one name in many namespaces", alike),
        ("many namespaces", bound),
        ("open tags", format!("{NAMED}{}", "<g>".repeat(300_000))),
    ] {
        let found = soon(&fonts, name, &svg);
        assert_eq!((found.pixel, found.invalid()), (None, None), "{name}");
    }
    let again = numbered(60_000, |i| format!("<g xmlns:a='u{i}'/>"));
    let found = soon(
        &fonts,
        "one prefix with many namespaces",
        &format!("{NAMED}{again}{BOX}</svg>"),
    );
    assert_eq!(found.pixel, Some(BLUE));
}
