use super::rules::{self, Palette};
use crate::chart::Theme;
use crate::color::Rgba;
use crate::display::{Item, Radii, Rect, Shape};
use tiny_skia::Transform;

const PRIMER_CHECK: &str = "M11.78.22a.75.75 0 0 1 0 1.061L4.52 8.541a.75.75 0 0 1-1.062 0L.202 5.285a.75.75 0 0 1 1.061-1.061l2.725 2.723L10.718.22a.75.75 0 0 1 1.062 0";
const PRIMER_CHECK_BOX: [f32; 2] = [12.0, 9.0];

pub(crate) fn primer(rect: Rect, checked: bool, pal: &Palette, dpr: f32) -> Vec<Item> {
    let shape = Shape {
        rect,
        radii: Radii::all(rules::TASK_CHECKBOX_RADIUS),
    };
    let border = rules::TASK_CHECKBOX_BORDER;
    if !checked {
        return vec![
            Item::Fill {
                shape: shape.under_border(border, pal.task_unchecked_border),
                color: pal.task_unchecked,
            },
            Item::Border {
                shape,
                width: border,
                color: pal.task_unchecked_border,
            },
        ];
    }
    let mask_w = rect.w * rules::TASK_CHECK_MASK;
    let [box_w, box_h] = PRIMER_CHECK_BOX;
    let mask_h = box_h * mask_w / box_w;
    let whole = |at: f32, size: f32| (at.round(), (at.round() + size).round() - at.round());
    let (left, wide) = whole((rect.w - mask_w) / 2.0, mask_w);
    let (top, high) = whole((rect.h - mask_h) / 2.0, mask_h);
    let place = Transform::from_row(
        wide / box_w,
        0.0,
        0.0,
        high / box_h,
        rect.x + left,
        rect.y + top,
    );
    vec![
        Item::Fill {
            shape,
            color: pal.task_checked,
        },
        Item::Polygons {
            polygons: crate::paint::icon(PRIMER_CHECK, place, dpr),
            color: pal.task_check,
        },
    ]
}

struct Native {
    lighten: Rgba,
    background: Rgba,
    border: Rgba,
    accent: Rgba,
}

const NATIVE_LIGHT: Native = Native {
    lighten: Rgba {
        r: 0xa9,
        g: 0xa9,
        b: 0xa9,
        a: 0x33,
    },
    background: Rgba {
        r: 0xff,
        g: 0xff,
        b: 0xff,
        a: 0x99,
    },
    border: Rgba {
        r: 0x76,
        g: 0x76,
        b: 0x76,
        a: 0x4d,
    },
    accent: Rgba {
        r: 0x76,
        g: 0x76,
        b: 0x76,
        a: 0x4d,
    },
};

const NATIVE_DARK: Native = Native {
    lighten: Rgba {
        r: 0x3b,
        g: 0x3b,
        b: 0x3b,
        a: 0xff,
    },
    background: Rgba {
        r: 0x3b,
        g: 0x3b,
        b: 0x3b,
        a: 0xff,
    },
    border: Rgba {
        r: 0x62,
        g: 0x62,
        b: 0x62,
        a: 0xff,
    },
    accent: Rgba {
        r: 0x75,
        g: 0x75,
        b: 0x75,
        a: 0xff,
    },
};

const NATIVE_RADIUS: f32 = 2.0;
const NATIVE_BORDER: f32 = 1.0;
const NATIVE_BACKGROUND_INSET: f32 = 0.2;
const NATIVE_CHECK_WIDTH: f32 = 0.16;

pub(crate) fn native(rect: Rect, checked: bool, theme: Theme) -> Vec<Item> {
    let c = match theme {
        Theme::Light => &NATIVE_LIGHT,
        Theme::Dark => &NATIVE_DARK,
    };
    let inset = |d: f32, radius: f32| Shape {
        rect: Rect {
            x: rect.x + d,
            y: rect.y + d,
            w: rect.w - 2.0 * d,
            h: rect.h - 2.0 * d,
        },
        radii: Radii::all(radius),
    };
    let back = inset(NATIVE_BACKGROUND_INSET * NATIVE_BORDER, NATIVE_RADIUS);
    let mut out = vec![
        Item::Fill {
            shape: back,
            color: c.lighten,
        },
        Item::Fill {
            shape: back,
            color: c.background,
        },
    ];
    if !checked {
        out.push(Item::Border {
            shape: inset(0.0, NATIVE_RADIUS + NATIVE_BORDER / 2.0),
            width: NATIVE_BORDER,
            color: c.border,
        });
        return out;
    }
    out.push(Item::Fill {
        shape: inset(0.0, NATIVE_RADIUS),
        color: c.accent,
    });
    let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
    let points = [
        [x + w * 0.2, y + h / 2.0],
        [x + w * 0.4, y + h / 2.0 + h * 0.2],
        [x + w - w * 0.2, y + h * 0.2],
    ];
    out.push(Item::Polygons {
        polygons: vec![stroke(&points, h * NATIVE_CHECK_WIDTH)],
        color: c.background,
    });
    out
}

fn stroke(points: &[[f32; 2]; 3], width: f32) -> Vec<[f32; 2]> {
    let half = width / 2.0;
    let normal = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        [-dy / len * half, dx / len * half]
    };
    let [p0, p1, p2] = *points;
    let n0 = normal(p0, p1);
    let n1 = normal(p1, p2);
    let offset = |p: [f32; 2], n: [f32; 2], s: f32| [p[0] + n[0] * s, p[1] + n[1] * s];
    let join = |s: f32| {
        let a = offset(p1, n0, s);
        let b = offset(p1, n1, s);
        let d0 = [p1[0] - p0[0], p1[1] - p0[1]];
        let d1 = [p2[0] - p1[0], p2[1] - p1[1]];
        let cross = d0[0] * d1[1] - d0[1] * d1[0];
        let t = ((b[0] - a[0]) * d1[1] - (b[1] - a[1]) * d1[0]) / cross;
        [a[0] + d0[0] * t, a[1] + d0[1] * t]
    };
    vec![
        offset(p0, n0, 1.0),
        join(1.0),
        offset(p2, n1, 1.0),
        offset(p2, n1, -1.0),
        join(-1.0),
        offset(p0, n0, -1.0),
    ]
}
