use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::OnceLock;

const SIZE: usize = 256;

struct Lattice {
    order: [usize; 2 * SIZE + 2],
    slopes: [[[f32; 2]; 2 * SIZE + 2]; 4],
}

fn next(seed: i64) -> i64 {
    let next = 16_807 * (seed % 127_773) - 2_836 * (seed / 127_773);
    if next <= 0 {
        next + 2_147_483_647
    } else {
        next
    }
}

fn lattice() -> &'static Lattice {
    static LATTICE: OnceLock<Box<Lattice>> = OnceLock::new();
    LATTICE.get_or_init(|| {
        let mut out = Box::new(Lattice {
            order: [0; 2 * SIZE + 2],
            slopes: [[[0.0; 2]; 2 * SIZE + 2]; 4],
        });
        let mut seed = 1;
        for slopes in &mut out.slopes {
            for slope in &mut slopes[..SIZE] {
                let [x, y] = [0; 2].map(|_| {
                    seed = next(seed);
                    let size = SIZE as i64;
                    (seed % (2 * size) - size) as f32 / size as f32
                });
                let length = (x * x + y * y).sqrt();
                *slope = [x / length, y / length];
            }
        }
        for i in 0..SIZE {
            out.order[i] = i;
        }
        for i in (1..SIZE).rev() {
            seed = next(seed);
            out.order.swap(i, seed as usize % SIZE);
        }
        for i in 0..SIZE + 2 {
            out.order[SIZE + i] = out.order[i];
            for slopes in &mut out.slopes {
                slopes[SIZE + i] = slopes[i];
            }
        }
        out
    })
}

pub(super) fn fractal(x: f32, y: f32) -> [f32; 3] {
    let lattice = lattice();
    let axis = |v: f32| {
        let v = v + 4_096.0;
        let whole = v.floor();
        let cell = (whole as i64).rem_euclid(SIZE as i64) as usize;
        (cell, (cell + 1) % SIZE, v - whole)
    };
    let ((x0, x1, x), (y0, y1, y)) = (axis(x), axis(y));
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (smooth(x), smooth(y));
    let (left, right) = (lattice.order[x0], lattice.order[x1]);
    let corners = [left + y0, right + y0, left + y1, right + y1].map(|i| lattice.order[i]);
    let value = |channel: usize| {
        let slopes = &lattice.slopes[channel];
        let dot = |corner: usize, dx: f32, dy: f32| {
            let [a, b] = slopes[corners[corner]];
            (x - dx) * a + (y - dy) * b
        };
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let top = mix(dot(0, 0.0, 0.0), dot(1, 1.0, 0.0), sx);
        let bottom = mix(dot(2, 0.0, 1.0), dot(3, 1.0, 1.0), sx);
        ((mix(top, bottom, sy) + 1.0) / 2.0).clamp(0.0, 1.0)
    };
    let alpha = value(3);
    let stored = (alpha * 255.0).round().max(1.0);
    [0, 1, 2].map(|k| ((value(k) * alpha * 255.0).round() / stored).min(1.0))
}

type Cells = [AtomicU32; 1 << 16];

fn through(cells: &Cells, curve: fn(f32) -> f32, [r, g, b, a]: [u8; 4]) -> [f32; 4] {
    let color = [r, g, b].map(|c| {
        let cell = &cells[usize::from(a) << 8 | usize::from(c)];
        if let Some(known) = cell.load(Relaxed).checked_sub(1) {
            return f32::from_bits(known);
        }
        let shown = curve(f32::from(c.min(a)) / f32::from(a.max(1))) * f32::from(a);
        cell.store(shown.to_bits() + 1, Relaxed);
        shown
    });
    [color[0], color[1], color[2], f32::from(a)]
}

pub(super) fn linear(pixel: [u8; 4]) -> [f32; 4] {
    static CELLS: Cells = [const { AtomicU32::new(0) }; 1 << 16];
    through(&CELLS, exact_line, pixel)
}

fn exact_line(v: f32) -> f32 {
    match v <= 0.040_45 {
        true => v / 12.92,
        false => libm::powf((v + 0.055) / 1.055, 2.4),
    }
}

pub(super) fn encoded(pixel: [u8; 4]) -> [f32; 4] {
    static CELLS: Cells = [const { AtomicU32::new(0) }; 1 << 16];
    through(&CELLS, exact_curve, pixel)
}

fn exact_curve(v: f32) -> f32 {
    match v <= 0.003_130_8 {
        true => 12.92 * v,
        false => 1.055 * libm::powf(v, 1.0 / 2.4) - 0.055,
    }
}

const STEPS: usize = 4_096;
type Points = OnceLock<Vec<f32>>;

fn read(points: &'static Points, exact: fn(f32) -> f32, v: f32) -> f32 {
    let points = points.get_or_init(|| {
        let share = |i: usize| i as f32 / STEPS as f32;
        (0..=STEPS).map(|i| exact(share(i))).collect()
    });
    let at = v.clamp(0.0, 1.0) * STEPS as f32;
    let i = (at as usize).min(STEPS - 1);
    points[i] + (points[i + 1] - points[i]) * (at - i as f32)
}

pub(super) fn curve(v: f32) -> f32 {
    static POINTS: Points = OnceLock::new();
    read(&POINTS, exact_curve, v)
}

pub(super) fn straight(v: f32) -> f32 {
    static POINTS: Points = OnceLock::new();
    read(&POINTS, exact_line, v)
}
