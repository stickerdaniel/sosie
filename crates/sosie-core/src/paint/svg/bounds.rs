use super::transform::Matrix;
use tiny_skia::Rect;

#[derive(Clone, Copy, Default)]
pub(super) struct Bounds {
    pub at: (f32, f32),
    pub size: (f32, f32),
}

impl From<Rect> for Bounds {
    fn from(r: Rect) -> Bounds {
        Bounds {
            at: (r.left(), r.top()),
            size: (r.width(), r.height()),
        }
    }
}

impl Bounds {
    pub fn rect(&self) -> Option<Rect> {
        Rect::from_xywh(self.at.0, self.at.1, self.size.0, self.size.1)
    }

    pub fn is_flat(&self) -> bool {
        self.size.0 <= 0.0 || self.size.1 <= 0.0
    }

    pub fn units(&self) -> Matrix {
        let ((x, y), (w, h)) = (self.at, self.size);
        Matrix::translate(x, y).pre_concat(Matrix::scale(w, h))
    }

    pub fn grown(self, by: f32) -> Bounds {
        Bounds {
            at: (self.at.0 - by, self.at.1 - by),
            size: (self.size.0 + 2.0 * by, self.size.1 + 2.0 * by),
        }
    }

    pub fn joined(self, other: Bounds) -> Bounds {
        let ends = |b: Bounds| (b.at.0 + b.size.0, b.at.1 + b.size.1);
        let (own, others) = (ends(self), ends(other));
        let at = (self.at.0.min(other.at.0), self.at.1.min(other.at.1));
        let side = |from: f32, to: f32| match to - from {
            side if from + side < to => side.next_up(),
            side => side,
        };
        let size = (
            side(at.0, own.0.max(others.0)),
            side(at.1, own.1.max(others.1)),
        );
        Bounds { at, size }
    }

    pub fn mapped(self, by: Matrix) -> Option<Bounds> {
        let area = Bounds::from(by.mapped(self.rect()?)?);
        let size = match by.only_moves() {
            true => self.size,
            false => area.size,
        };
        Some(Bounds { size, ..area })
    }
}
