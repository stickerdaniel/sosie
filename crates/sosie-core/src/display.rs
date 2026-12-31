use crate::color::Rgba;
use crate::fonts::FaceId;
use crate::paint::{floor64, Bitmap};
use std::sync::Arc;
use tiny_skia::Transform;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Corner {
    pub x: f32,
    pub y: f32,
}

impl Corner {
    pub const fn round(r: f32) -> Corner {
        Corner { x: r, y: r }
    }

    pub fn map(self, f: impl Fn(f32) -> f32) -> Corner {
        Corner {
            x: f(self.x),
            y: f(self.y),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Radii {
    pub tl: Corner,
    pub tr: Corner,
    pub br: Corner,
    pub bl: Corner,
}

impl Radii {
    pub const fn all(r: f32) -> Radii {
        Radii::ellipse(r, r)
    }

    pub const fn ellipse(x: f32, y: f32) -> Radii {
        let c = Corner { x, y };
        Radii {
            tl: c,
            tr: c,
            br: c,
            bl: c,
        }
    }

    pub const fn corners(tl: f32, tr: f32, br: f32, bl: f32) -> Radii {
        Radii {
            tl: Corner::round(tl),
            tr: Corner::round(tr),
            br: Corner::round(br),
            bl: Corner::round(bl),
        }
    }

    pub fn spread(self, s: f32) -> Radii {
        self.map(|r| match r >= s {
            true => r + s,
            false => r + s * (1.0 + (r / s - 1.0).powi(3)),
        })
    }

    pub fn map(self, f: impl Fn(f32) -> f32) -> Radii {
        Radii {
            tl: self.tl.map(&f),
            tr: self.tr.map(&f),
            br: self.br.map(&f),
            bl: self.bl.map(&f),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Shape {
    pub rect: Rect,
    pub radii: Radii,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphPos {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Notdef {
    pub ch: char,
    pub glyph: usize,
    pub advance: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Fill {
        shape: Shape,
        color: Rgba,
    },
    ClippedFill {
        shape: Shape,
        clip: Shape,
        color: Rgba,
    },
    Border {
        shape: Shape,
        width: f32,
        color: Rgba,
    },
    Ring {
        outer: Shape,
        inner: Shape,
        color: Rgba,
    },
    OpenLeftBorder {
        rect: Rect,
        right_radius: f32,
        clip: Shape,
        width: f32,
        color: Rgba,
    },
    Icon {
        path: &'static str,
        place: Transform,
        color: Rgba,
    },
    Polygons {
        polygons: Vec<Vec<[f32; 2]>>,
        color: Rgba,
    },
    Hatch {
        shape: Shape,
        clip: Shape,
        color: Rgba,
        stripe: f32,
        period: f32,
    },
    Glyphs {
        face: FaceId,
        size: f32,
        color: Rgba,
        x: f32,
        baseline: f32,
        glyphs: Vec<GlyphPos>,
        notdef: Vec<Notdef>,
    },
    ClipText {
        rect: Option<Rect>,
    },
    TextBackground {
        x0: f32,
        x1: f32,
        baseline: f32,
        ascent: f32,
        descent: f32,
        padding_y: f32,
        radii: Radii,
        color: Rgba,
    },
    Image {
        rect: Rect,
        clip: Shape,
        bitmap: Arc<Bitmap>,
    },
}

impl Rect {
    pub(crate) fn snapped(self, snap: impl Fn(f32) -> f32) -> Rect {
        let (x, y) = (self.x.round(), snap(self.y));
        Rect {
            x,
            y,
            w: (self.x + self.w).round() - x,
            h: snap(self.y + self.h) - y,
        }
    }

    pub(crate) fn moved(self, dx: f32, dy: f32) -> Rect {
        Rect {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }
}

impl Shape {
    pub fn shadow(self, spread: f32, color: Rgba, background: Rgba) -> Item {
        let Rect { x, y, w, h } = self.rect;
        let outer = Shape {
            rect: Rect {
                x: x - spread,
                y: y - spread,
                w: w + 2.0 * spread,
                h: h + 2.0 * spread,
            },
            radii: self.radii.spread(spread),
        };
        match background.a {
            255 => Item::Fill {
                shape: outer,
                color,
            },
            _ => Item::Ring {
                outer,
                inner: self,
                color,
            },
        }
    }

    pub fn under_border(self, width: f32, edge: Rgba) -> Shape {
        if edge.a < 255 || self.radii == Radii::default() {
            return self;
        }
        let Rect { x, y, w, h } = self.rect;
        Shape {
            rect: Rect {
                x: x + width / 2.0,
                y: y + width / 2.0,
                w: w - width,
                h: h - width,
            },
            radii: self.radii.map(|r| (r - width / 2.0).max(0.0)),
        }
    }

    fn moved(self, dx: f32, dy: f32) -> Shape {
        Shape {
            rect: self.rect.moved(dx, dy),
            ..self
        }
    }
}

impl Item {
    pub fn snapped(self, snap: impl Fn(f32) -> f32) -> Item {
        let Item::TextBackground {
            x0,
            x1,
            baseline,
            ascent,
            descent,
            padding_y,
            radii,
            color,
        } = self
        else {
            return self;
        };
        let pad = floor64(padding_y);
        let y = baseline - ascent - pad;
        let rect = Rect {
            x: x0,
            y,
            w: x1 - x0,
            h: baseline + descent + pad - y,
        };
        Item::Fill {
            shape: Shape {
                rect: rect.snapped(snap),
                radii,
            },
            color,
        }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Item::Fill { shape, .. } | Item::Border { shape, .. } => *shape = shape.moved(dx, dy),
            Item::ClippedFill { shape, clip, .. } | Item::Hatch { shape, clip, .. } => {
                *shape = shape.moved(dx, dy);
                *clip = clip.moved(dx, dy);
            }
            Item::Ring { outer, inner, .. } => {
                *outer = outer.moved(dx, dy);
                *inner = inner.moved(dx, dy);
            }
            Item::OpenLeftBorder { rect, clip, .. } => {
                *rect = rect.moved(dx, dy);
                *clip = clip.moved(dx, dy);
            }
            Item::Icon { place, .. } => *place = place.post_translate(dx, dy),
            Item::Polygons { polygons, .. } => {
                for p in polygons.iter_mut().flatten() {
                    p[0] += dx;
                    p[1] += dy;
                }
            }
            Item::Glyphs { x, baseline, .. } => {
                *x += dx;
                *baseline += dy;
            }
            Item::ClipText { rect } => *rect = rect.map(|r| r.moved(dx, dy)),
            Item::TextBackground {
                x0, x1, baseline, ..
            } => {
                *x0 += dx;
                *x1 += dx;
                *baseline += dy;
            }
            Item::Image { rect, clip, .. } => {
                *rect = rect.moved(dx, dy);
                *clip = clip.moved(dx, dy);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayList {
    pub width: f32,
    pub height: f32,
    pub background: Rgba,
    pub items: Vec<Item>,
}

impl DisplayList {
    pub fn new(width: f32, height: f32, background: Rgba) -> DisplayList {
        DisplayList {
            width,
            height,
            background,
            items: Vec::new(),
        }
    }

    pub fn push(&mut self, item: Item) {
        self.items.push(item);
    }
}
