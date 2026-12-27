mod common;

use common::{all_fonts, hex, json};
use serde::Deserialize;
use sosie_core::display::{Item, Radii, Rect, Shape};
use sosie_core::github::{render_markdown, Options, Surface};
use sosie_core::{rasterize, DisplayList, Fonts, Limits, Rgba, Theme};

const WIDTH: u32 = 12;
const HEIGHT: u32 = 6;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    Rgba { r, g, b, a }
}

fn shared(start: f32, length: f32, pixel: u32) -> f32 {
    let pixel = pixel as f32;
    ((start + length).min(pixel + 1.0) - start.max(pixel)).clamp(0.0, 1.0)
}

fn over(under: Rgba, color: Rgba, coverage: f32) -> Rgba {
    let share = (coverage * 255.0).round() as u32 + 1;
    let alpha = u32::from(color.a);
    let mix = |c: u8, d: u8| {
        let source = (u32::from(c) * alpha + 127) / 255 * share / 256;
        (source + u32::from(d) * (256 - alpha * share / 256) / 256) as u8
    };
    rgba(
        mix(color.r, under.r),
        mix(color.g, under.g),
        mix(color.b, under.b),
        255,
    )
}

#[test]
fn a_fill_covers_the_part_of_its_shape_inside_the_clip() {
    let clip = rect(2.0, 1.0, 8.0, 4.0);
    let fills = [
        (rect(0.0, 0.0, 6.5, 6.0), rgba(10, 20, 30, 255)),
        (rect(4.25, 2.0, 9.0, 2.5), rgba(200, 40, 90, 128)),
    ];
    let background = rgba(255, 255, 255, 255);
    let mut list = DisplayList::new(WIDTH as f32, HEIGHT as f32, background);
    list.items.push(Item::ClipText { rect: Some(clip) });
    list.items.extend(fills.map(|(rect, color)| Item::Fill {
        shape: Shape {
            rect,
            radii: Radii::default(),
        },
        color,
    }));
    let drawn = rasterize(&Fonts::new(), &list, 1.0, &Limits::default()).unwrap();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let covered = |r: Rect| shared(r.x, r.w, x) * shared(r.y, r.h, y);
            let expected = fills
                .into_iter()
                .filter(|_| covered(clip) == 1.0)
                .fold(background, |under, (r, color)| {
                    over(under, color, covered(r))
                });
            assert_eq!(drawn.pixel(x, y), Some(expected), "at {x},{y}");
        }
    }
}

#[derive(Deserialize)]
struct CodeColors {
    cases: Vec<CodeCase>,
}

#[derive(Deserialize)]
struct CodeCase {
    page: String,
    theme: String,
    width: f32,
    html: String,
    codes: Vec<CodeColor>,
}

#[derive(Deserialize)]
struct CodeColor {
    area: [u32; 4],
    color: String,
}

#[test]
fn inline_code_has_the_colors_of_github() {
    let fonts = all_fonts();
    let fixture: CodeColors = json("tests/fixtures/github/code-colors.json");
    for case in &fixture.cases {
        let theme = match case.theme.as_str() {
            "light" => Theme::Light,
            _ => Theme::Dark,
        };
        let opts = Options {
            surface: match case.page.as_str() {
                "file" => Surface::File,
                _ => Surface::Issue,
            },
            ..Options::new(case.width, theme)
        };
        let out = render_markdown(&fonts, &case.html, &opts).unwrap();
        let drawn = rasterize(&fonts, &out.list, 2.0, &Limits::default()).unwrap();
        for code in &case.codes {
            let [left, top, w, h] = code.area;
            for (x, y) in (top..top + h).flat_map(|y| (left..left + w).map(move |x| (x, y))) {
                assert_eq!(
                    drawn.pixel(x, y),
                    Some(hex(&code.color)),
                    "{} {} at {x},{y}: {}",
                    case.page,
                    case.theme,
                    case.html
                );
            }
        }
    }
}
