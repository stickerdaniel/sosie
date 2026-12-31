#![allow(dead_code)]

pub mod cost;
pub mod gates;
pub mod pools;

use serde::Deserialize;
use sosie_core::{
    layout, Advances, Chart, Direction, DisplayList, FamilyList, Fonts, Inline, InlineBackground,
    Item, Metric, Offset, OverflowWrap, Pack, Paragraph, Pixmap, Radii, Rect, Rgba, Shape,
    TextLayout, TextStyle, WhiteSpace, WordBreak,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const SANS: &str = r#""Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", Helvetica, Arial, sans-serif, "Apple Color Emoji", "Segoe UI Emoji""#;
pub const MONO: &str =
    r#"ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace"#;
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn read(rel: &str) -> Vec<u8> {
    let p = root().join(rel);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub fn json<T: for<'de> Deserialize<'de>>(rel: &str) -> T {
    serde_json::from_slice(&read(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

pub fn all_fonts() -> Fonts {
    with_packs(&Pack::LAZY)
}

pub fn with_packs(packs: &[Pack]) -> Fonts {
    let mut fonts = Fonts::new();
    for pack in packs {
        let asset = pack
            .asset()
            .unwrap_or_else(|| panic!("{pack:?} is not lazy"));
        fonts
            .register(read(asset))
            .unwrap_or_else(|e| panic!("{pack:?}: {e}"));
    }
    fonts
}

#[derive(Deserialize, Clone)]
pub struct SpanIn {
    pub t: String,
    pub k: String,
    pub w: u16,
    pub i: bool,
}

#[derive(Deserialize, Clone)]
pub struct LayoutIn {
    pub id: String,
    pub stratum: String,
    pub width: f32,
    pub block: String,
    pub spans: Vec<SpanIn>,
}

#[derive(Deserialize)]
pub struct ChromeLine {
    pub text: String,
    pub w: f32,
}

#[derive(Deserialize)]
pub struct ChromeLayout {
    pub id: String,
    pub height: f32,
    pub lines: Vec<ChromeLine>,
}

pub struct Theme {
    pub bg: Rgba,
    pub fg: Rgba,
    pub code: Rgba,
    pub pre: Rgba,
}

pub fn hex(s: &str) -> Rgba {
    Rgba::parse_hex(s).unwrap_or_else(|| panic!("bad color {s}"))
}

pub fn theme(name: &str) -> Theme {
    let v = if name == "light" {
        ["#ffffff", "#1f2328", "#818b981f", "#f6f8fa"]
    } else {
        ["#0d1117", "#f0f6fc", "#656c7633", "#151b23"]
    };
    Theme {
        bg: hex(v[0]),
        fg: hex(v[1]),
        code: hex(v[2]),
        pre: hex(v[3]),
    }
}

fn floor64(v: f32) -> f32 {
    (v * 64.0).floor() / 64.0
}

fn style(
    family: &str,
    size: f32,
    line_height: f32,
    white_space: WhiteSpace,
    tab_size: u32,
    color: Rgba,
) -> TextStyle {
    TextStyle {
        family: FamilyList::parse(family),
        size,
        line_height,
        weight: 400,
        italic: false,
        color,
        white_space,
        tab_size,
        background: None,
        vertical_align: 0.0,
        inline_block: false,
    }
}

pub fn block_style(block: &str, color: Rgba) -> (TextStyle, OverflowWrap) {
    match block {
        "pre" => (
            style(MONO, 11.9, floor64(11.9 * 1.45), WhiteSpace::Pre, 4, color),
            OverflowWrap::Normal,
        ),
        "cell" => (
            style(MONO, 12.0, 18.0, WhiteSpace::PreWrap, 8, color),
            OverflowWrap::Anywhere,
        ),
        _ => (
            style(SANS, 14.0, 21.0, WhiteSpace::Normal, 8, color),
            OverflowWrap::Anywhere,
        ),
    }
}

pub fn inlines(l: &LayoutIn, fg: Rgba, code: Rgba) -> (Paragraph, Vec<Inline>) {
    let (strut, overflow_wrap) = block_style(&l.block, fg);
    let spans = l
        .spans
        .iter()
        .map(|s| {
            let style = match (l.block.as_str(), s.k.as_str()) {
                ("p", "code") => TextStyle {
                    background: Some(InlineBackground {
                        padding_x: 0.4 * 11.9,
                        padding_y: 0.2 * 11.9,
                        radius: 6.0,
                        color: code,
                    }),
                    ..style(MONO, 11.9, 21.0, WhiteSpace::BreakSpaces, 4, fg)
                },
                ("p", _) => TextStyle {
                    weight: s.w,
                    italic: s.i,
                    ..strut.clone()
                },
                _ => strut.clone(),
            };
            Inline::Text {
                text: s.t.clone(),
                style,
            }
        })
        .collect();
    let rtl = l
        .spans
        .iter()
        .any(|s| s.t.chars().any(|c| ('\u{590}'..='\u{8ff}').contains(&c)));
    let para = Paragraph {
        width: l.width,
        strut,
        overflow_wrap,
        word_break: WordBreak::Normal,
        direction: if rtl { Direction::Auto } else { Direction::Ltr },
        dpr: 2.0,
        advances: Advances::Exact,
    };
    (para, spans)
}

pub fn lay_out(fonts: &Fonts, l: &LayoutIn) -> TextLayout {
    let (para, spans) = inlines(l, hex("#000000"), hex("#eeeeee"));
    layout(fonts, &para, &spans).unwrap_or_else(|e| panic!("{e}"))
}

#[derive(Deserialize, Clone)]
pub struct BoxIn {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    pub bw: f32,
    pub fill: String,
    pub border: String,
}

#[derive(Deserialize, Clone)]
pub struct PaintCase {
    pub id: String,
    pub stratum: String,
    pub theme: String,
    pub kind: String,
    #[serde(default)]
    pub block: String,
    pub width: f32,
    #[serde(default)]
    pub height: f32,
    #[serde(default)]
    pub spans: Vec<SpanIn>,
    #[serde(default)]
    pub boxes: Vec<BoxIn>,
}

#[derive(Deserialize)]
pub struct CaseBox {
    pub id: String,
    pub w: f32,
    pub h: f32,
    #[serde(rename = "rawH")]
    pub raw_h: f32,
}

const CASE_PADDING: f32 = 8.0;
const PRE_PADDING: f32 = 16.0;

fn case_frame(width: f32, height: f32, bg: Rgba) -> DisplayList {
    let clip = height.ceil();
    let bottom = height.round();
    if bottom == clip {
        return DisplayList::new(width, clip, bg);
    }
    let mut list = DisplayList::new(width, clip, Rgba::WHITE);
    list.push(Item::Fill {
        shape: Shape {
            rect: Rect {
                w: width,
                h: bottom,
                ..Rect::default()
            },
            radii: Radii::default(),
        },
        color: bg,
    });
    list
}

pub fn layout_in(c: &PaintCase) -> LayoutIn {
    LayoutIn {
        id: c.id.clone(),
        stratum: c.stratum.clone(),
        width: c.width,
        block: c.block.clone(),
        spans: c.spans.clone(),
    }
}

pub fn paint_case(fonts: &Fonts, c: &PaintCase) -> (DisplayList, f32) {
    let t = theme(&c.theme);
    let o = CASE_PADDING;
    if c.kind == "shapes" {
        let height = c.height + 2.0 * o;
        let mut list = case_frame(c.width + 2.0 * o, height, t.bg);
        for b in &c.boxes {
            let shape = Shape {
                rect: Rect {
                    x: o + b.x,
                    y: o + b.y,
                    w: b.w,
                    h: b.h,
                },
                radii: Radii::all(b.r),
            };
            list.push(Item::Fill {
                shape: shape.under_border(b.bw, hex(&b.border)),
                color: hex(&b.fill),
            });
            if b.bw > 0.0 {
                list.push(Item::Border {
                    shape,
                    width: b.bw,
                    color: hex(&b.border),
                });
            }
        }
        return (list, height);
    }
    let (mut para, spans) = inlines(&layout_in(c), t.fg, t.code);
    para.advances = Advances::FreeType;
    let text = layout(fonts, &para, &spans).unwrap_or_else(|e| panic!("{e}"));
    let pre = c.block == "pre";
    let inset = if pre { o + PRE_PADDING } else { o };
    let height = text.height + 2.0 * inset;
    let mut list = case_frame(c.width + 2.0 * inset, height, t.bg);
    if pre {
        list.push(Item::Fill {
            shape: Shape {
                rect: Rect {
                    x: o,
                    y: o,
                    w: c.width + 2.0 * PRE_PADDING,
                    h: (text.height + 2.0 * PRE_PADDING).round(),
                },
                radii: Radii::all(6.0),
            },
            color: t.pre,
        });
    }
    let snap = |y: f32| (y + 0.5).floor();
    let mut rows = DisplayList::new(0.0, 0.0, t.bg);
    text.paint_snapped(&mut rows, inset, inset, |_| Offset::default(), snap);
    for item in rows.items {
        list.push(item.snapped(snap));
    }
    (list, height)
}

pub fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut rd = dec.read_info().expect("png header");
    let mut buf = vec![0; rd.output_buffer_size().expect("png size")];
    let info = rd.next_frame(&mut buf).expect("png frame");
    let px = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..info.buffer_size()]
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        t => panic!("unsupported png color type {t:?}"),
    };
    (info.width, info.height, px)
}

pub fn decode_webp(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut dec = webp::WebPDecoder::new(std::io::Cursor::new(bytes)).expect("webp header");
    let (w, h) = dec.dimensions();
    let mut buf = vec![0; dec.output_buffer_size().expect("webp size")];
    dec.read_image(&mut buf).expect("webp image");
    let px = if dec.has_alpha() {
        buf
    } else {
        buf.as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect()
    };
    (w, h, px)
}

pub fn pixmap(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Pixmap {
    let rgba = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| f(x, y))
        .collect();
    Pixmap {
        width,
        height,
        rgba,
        pictures: true,
    }
}

pub fn outside([x, y, w, h]: [f32; 4], dpr: f32, width: u32, height: u32) -> Vec<bool> {
    let x0 = ((x - 1.0) * dpr).floor().max(0.0) as u32;
    let y0 = ((y - 1.0) * dpr).floor().max(0.0) as u32;
    let x1 = (((x + w + 1.0) * dpr).ceil() as u32).min(width);
    let y1 = (((y + h + 1.0) * dpr).ceil() as u32).min(height);
    (0..height)
        .flat_map(|y| (0..width).map(move |x| !(x0..x1).contains(&x) || !(y0..y1).contains(&y)))
        .collect()
}

pub fn write_report(name: &str, value: &serde_json::Value) {
    let tmp = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let dir = tmp.parent().unwrap_or(tmp).join("parity");
    std::fs::create_dir_all(&dir).expect("report dir");
    std::fs::write(
        dir.join(name),
        serde_json::to_string_pretty(value).expect("report json"),
    )
    .expect("report write");
}

pub fn metric(name: &str, unit: &str, before: f64, after: f64, lower_is_better: bool) -> Metric {
    Metric {
        name: name.to_string(),
        unit: unit.to_string(),
        before,
        after,
        lower_is_better,
    }
}

pub fn reference_metrics() -> Vec<Metric> {
    vec![
        metric("First Contentful Paint", "ms", 1136.0, 588.0, true),
        metric("Largest Contentful Paint", "ms", 1136.0, 774.0, true),
        metric("JavaScript bundle", "kB", 292.5, 297.2, true),
        metric("Lighthouse score", "", 91.0, 91.0, false),
    ]
}

pub fn reference_chart() -> Chart {
    Chart::new(Some("Performance".to_string()), reference_metrics()).expect("reference chart")
}

fn png_crate_balanced(p: &Pixmap) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, p.width, p.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Balanced);
    enc.set_filter(png::Filter::Adaptive);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&p.rgba))
        .expect("png crate");
    out
}

pub fn assert_png_no_larger_than_png_crate(set: &str, pixmaps: &[(String, Pixmap)]) {
    let (mut ours, mut theirs) = (0, 0);
    for (key, p) in pixmaps {
        let png = sosie_core::encode_png(p);
        let base = png_crate_balanced(p);
        assert!(decode_png(&png).2 == p.rgba, "{set} {key}: pixels differ");
        assert!(
            png.len() * 100 <= base.len() * 101,
            "{set} {key}: {} B against {} B from png Balanced",
            png.len(),
            base.len()
        );
        ours += png.len();
        theirs += base.len();
    }
    println!("{set}: encode_png {ours} B, png Balanced {theirs} B");
    assert!(ours <= theirs, "{set}: {ours} B against {theirs} B");
}

pub fn svg_file(svg: &[u8]) -> Arc<[u8]> {
    let text = String::from_utf8_lossy(svg);
    let tag = text.split_once("<svg").map(|(before, rest)| {
        let named = rest
            .split('>')
            .next()
            .is_some_and(|tag| tag.contains("xmlns="));
        (before, rest, named)
    });
    match tag {
        Some((before, rest, false)) => Arc::from(
            format!(
                "{before}<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"{rest}"
            )
            .into_bytes(),
        ),
        _ => Arc::from(svg),
    }
}
