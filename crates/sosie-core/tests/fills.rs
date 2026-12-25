use sosie_core::display::{Item, Radii, Rect, Shape};
use sosie_core::{rasterize, DisplayList, Fonts, Limits, Rgba};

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
    let covered = (coverage * 255.0).round();
    let alpha = (covered * f32::from(color.a) / 255.0).round() / 255.0;
    let mix = |c: u8, d: u8| (f32::from(c) * alpha + f32::from(d) * (1.0 - alpha)).round() as u8;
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
