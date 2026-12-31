use super::transform::Matrix;
use tiny_skia::{Rect, Transform};

#[derive(Clone, Copy, Default)]
pub(super) struct Sight {
    at: [f32; 2],
    size: [f32; 2],
}

impl From<Rect> for Sight {
    fn from(r: Rect) -> Sight {
        Sight::new([r.left(), r.top(), r.width(), r.height()])
    }
}

impl Sight {
    pub fn new([x, y, w, h]: [f32; 4]) -> Sight {
        let (at, size) = ([x, y], [w, h]);
        Sight { at, size }
    }

    pub fn inside(self, view: Matrix) -> Sight {
        let (corner, scale) = ([view.0[4], view.0[5]], [view.0[0], view.0[3]]);
        Sight {
            at: [0, 1].map(|i| ((f64::from(self.at[i]) - corner[i]) / scale[i]) as f32),
            size: [0, 1].map(|i| (f64::from(self.size[i]) / scale[i]) as f32),
        }
    }

    pub fn grown(self, by: f32) -> Sight {
        Sight {
            at: self.at.map(|v| v - by),
            size: self.size.map(|v| v + 2.0 * by),
        }
    }

    pub fn whole(self) -> Sight {
        let at = self.at.map(f32::floor);
        let end = self.end().map(f32::ceil);
        Sight {
            at,
            size: [0, 1].map(|i| end[i] - at[i]),
        }
    }

    pub fn mapped(self, by: Transform) -> Sight {
        let Transform {
            sx,
            kx,
            ky,
            sy,
            tx,
            ty,
        } = by;
        if [kx, ky] == [0.0, 0.0] && sx >= 0.0 && sy >= 0.0 {
            return Sight {
                at: [self.at[0] * sx + tx, self.at[1] * sy + ty],
                size: [self.size[0] * sx, self.size[1] * sy],
            };
        }
        let [[left, top], [right, bottom]] = [self.at, self.end()];
        let corners = [(left, top), (right, top), (right, bottom), (left, bottom)];
        let across = corners.map(|(x, y)| x * sx + y * kx + tx);
        let down = corners.map(|(x, y)| x * ky + y * sy + ty);
        let at = [across, down].map(|v| v.into_iter().fold(f32::INFINITY, f32::min));
        let end = [across, down].map(|v| v.into_iter().fold(f32::NEG_INFINITY, f32::max));
        Sight {
            at,
            size: [0, 1].map(|i| end[i] - at[i]),
        }
    }

    pub fn joined(self, other: Sight) -> Sight {
        let (one, two) = (self.end(), other.end());
        let at = [0, 1].map(|i| self.at[i].min(other.at[i]));
        Sight {
            at,
            size: [0, 1].map(|i| one[i].max(two[i]) - at[i]),
        }
    }

    pub fn shared(self, other: Sight) -> Sight {
        let (one, two) = (self.end(), other.end());
        let at = [0, 1].map(|i| self.at[i].max(other.at[i]));
        let size = [0, 1].map(|i| one[i].min(two[i]) - at[i]);
        let shared = Sight { at, size };
        if self.is_empty() || other.is_empty() || shared.is_empty() {
            return Sight::default();
        }
        shared
    }

    pub fn is_empty(self) -> bool {
        self.size.iter().any(|v| *v <= 0.0)
    }

    fn end(self) -> [f32; 2] {
        [0, 1].map(|i| self.at[i] + self.size[i])
    }
}
