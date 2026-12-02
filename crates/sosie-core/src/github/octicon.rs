use std::f32::consts::PI;

pub(crate) const CHEVRON_DOWN: &str = "M12.78 5.22a.749.749 0 0 1 0 1.06l-4.25 4.25a.749.749 0 0 1-1.06 0L3.22 6.28a.749.749 0 1 1 1.06-1.06L8 8.939l3.72-3.719a.749.749 0 0 1 1.06 0Z";
pub(crate) const EYE: &str = "M8 2c1.981 0 3.671.992 4.933 2.078 1.27 1.091 2.187 2.345 2.637 3.023a1.62 1.62 0 0 1 0 1.798c-.45.678-1.367 1.932-2.637 3.023C11.67 13.008 9.981 14 8 14c-1.981 0-3.671-.992-4.933-2.078C1.797 10.83.88 9.576.43 8.898a1.62 1.62 0 0 1 0-1.798c.45-.677 1.367-1.931 2.637-3.022C4.33 2.992 6.019 2 8 2ZM1.679 7.932a.12.12 0 0 0 0 .136c.411.622 1.241 1.75 2.366 2.717C5.176 11.758 6.527 12.5 8 12.5c1.473 0 2.825-.742 3.955-1.715 1.124-.967 1.954-2.096 2.366-2.717a.12.12 0 0 0 0-.136c-.412-.621-1.242-1.75-2.366-2.717C10.824 4.242 9.473 3.5 8 3.5c-1.473 0-2.825.742-3.955 1.715-1.124.967-1.954 2.096-2.366 2.717ZM8 10a2 2 0 1 1-.001-3.999A2 2 0 0 1 8 10Z";
pub(crate) const CHECK: &str = "M13.78 4.22a.75.75 0 0 1 0 1.06l-7.25 7.25a.75.75 0 0 1-1.06 0L2.22 9.28a.751.751 0 0 1 .018-1.042.751.751 0 0 1 1.042-.018L6 10.94l6.72-6.72a.75.75 0 0 1 1.06 0Z";
pub(crate) const NO_ENTRY: &str = "M4.25 7.25a.75.75 0 0 0 0 1.5h7.5a.75.75 0 0 0 0-1.5h-7.5ZM16 8A8 8 0 1 1 0 8a8 8 0 0 1 16 0Zm-1.5 0a6.5 6.5 0 1 0-13 0 6.5 6.5 0 0 0 13 0Z";
pub(crate) const FILE_DIFF: &str = "M1 1.75C1 .784 1.784 0 2.75 0h7.586c.464 0 .909.184 1.237.513l2.914 2.914c.329.328.513.773.513 1.237v9.586A1.75 1.75 0 0 1 13.25 16H2.75A1.75 1.75 0 0 1 1 14.25Zm1.75-.25a.25.25 0 0 0-.25.25v12.5c0 .138.112.25.25.25h10.5a.25.25 0 0 0 .25-.25V4.664a.25.25 0 0 0-.073-.177l-2.914-2.914a.25.25 0 0 0-.177-.073ZM8 3.25a.75.75 0 0 1 .75.75v1.5h1.5a.75.75 0 0 1 0 1.5h-1.5v1.5a.75.75 0 0 1-1.5 0V7h-1.5a.75.75 0 0 1 0-1.5h1.5V4A.75.75 0 0 1 8 3.25Zm-3 8a.75.75 0 0 1 .75-.75h4.5a.75.75 0 0 1 0 1.5h-4.5a.75.75 0 0 1-.75-.75Z";

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b',' | b'\n' | b'\t') {
            self.i += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }

    fn at_number(&mut self) -> bool {
        self.skip();
        self.s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    }

    fn flag(&mut self) -> f32 {
        self.skip();
        let c = self.s.get(self.i).copied().unwrap_or(b'0');
        self.i += 1;
        if c == b'1' {
            1.0
        } else {
            0.0
        }
    }

    fn number(&mut self) -> f32 {
        self.skip();
        let start = self.i;
        if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else if c == b'e' || c == b'E' {
                self.i += 1;
                if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or(0.0)
    }
}

fn cubic(out: &mut Vec<[f32; 2]>, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]) {
    const STEPS: usize = 16;
    for k in 1..=STEPS {
        let t = k as f32 / STEPS as f32;
        let u = 1.0 - t;
        let a = u * u * u;
        let b = 3.0 * u * u * t;
        let c = 3.0 * u * t * t;
        let d = t * t * t;
        out.push([
            a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
            a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
        ]);
    }
}

#[allow(clippy::too_many_arguments)]
fn arc(
    out: &mut Vec<[f32; 2]>,
    from: [f32; 2],
    rx: f32,
    ry: f32,
    rot: f32,
    large: f32,
    sweep: f32,
    to: [f32; 2],
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        out.push(to);
        return;
    }
    let phi = rot.to_radians();
    let (sin, cos) = phi.sin_cos();
    let dx = (from[0] - to[0]) / 2.0;
    let dy = (from[1] - to[1]) / 2.0;
    let x1 = cos * dx + sin * dy;
    let y1 = -sin * dx + cos * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut coef = if den > 0.0 { (num / den).sqrt() } else { 0.0 };
    if (large != 0.0) == (sweep != 0.0) {
        coef = -coef;
    }
    let cx1 = coef * rx * y1 / ry;
    let cy1 = -coef * ry * x1 / rx;
    let cx = cos * cx1 - sin * cy1 + (from[0] + to[0]) / 2.0;
    let cy = sin * cx1 + cos * cy1 + (from[1] + to[1]) / 2.0;
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let t1 = angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = angle(
        (x1 - cx1) / rx,
        (y1 - cy1) / ry,
        (-x1 - cx1) / rx,
        (-y1 - cy1) / ry,
    );
    if sweep == 0.0 && dt > 0.0 {
        dt -= 2.0 * PI;
    } else if sweep != 0.0 && dt < 0.0 {
        dt += 2.0 * PI;
    }
    let steps = ((dt.abs() / (PI / 16.0)).ceil() as usize).max(2);
    for k in 1..=steps {
        let t = t1 + dt * k as f32 / steps as f32;
        let (st, ct) = t.sin_cos();
        out.push([
            cos * rx * ct - sin * ry * st + cx,
            sin * rx * ct + cos * ry * st + cy,
        ]);
    }
}

pub(crate) fn polygons(d: &str, scale: f32, x: f32, y: f32) -> Vec<Vec<[f32; 2]>> {
    let mut lx = Lexer {
        s: d.as_bytes(),
        i: 0,
    };
    let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut cur: Vec<[f32; 2]> = Vec::new();
    let mut p = [0.0f32, 0.0];
    let mut start = p;
    let mut last_ctrl: Option<[f32; 2]> = None;
    let mut cmd = b'M';
    loop {
        if let Some(c) = lx.command() {
            cmd = c;
        } else if !lx.at_number() {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { p } else { [0.0, 0.0] };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
                p = [base[0] + lx.number(), base[1] + lx.number()];
                start = p;
                cur.push(p);
                cmd = if rel { b'l' } else { b'L' };
                last_ctrl = None;
            }
            b'L' => {
                p = [base[0] + lx.number(), base[1] + lx.number()];
                cur.push(p);
                last_ctrl = None;
            }
            b'H' => {
                p = [base[0] + lx.number(), p[1]];
                cur.push(p);
                last_ctrl = None;
            }
            b'V' => {
                p = [p[0], base[1] + lx.number()];
                cur.push(p);
                last_ctrl = None;
            }
            b'C' => {
                let c1 = [base[0] + lx.number(), base[1] + lx.number()];
                let c2 = [base[0] + lx.number(), base[1] + lx.number()];
                let e = [base[0] + lx.number(), base[1] + lx.number()];
                cubic(&mut cur, p, c1, c2, e);
                last_ctrl = Some(c2);
                p = e;
            }
            b'S' => {
                let c1 = last_ctrl.map_or(p, |c| [2.0 * p[0] - c[0], 2.0 * p[1] - c[1]]);
                let c2 = [base[0] + lx.number(), base[1] + lx.number()];
                let e = [base[0] + lx.number(), base[1] + lx.number()];
                cubic(&mut cur, p, c1, c2, e);
                last_ctrl = Some(c2);
                p = e;
            }
            b'A' => {
                let rx = lx.number();
                let ry = lx.number();
                let rot = lx.number();
                let large = lx.flag();
                let sweep = lx.flag();
                let e = [base[0] + lx.number(), base[1] + lx.number()];
                arc(&mut cur, p, rx, ry, rot, large, sweep, e);
                p = e;
                last_ctrl = None;
            }
            b'Z' => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                p = start;
                cur.push(p);
                last_ctrl = None;
            }
            _ => break,
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    for poly in &mut out {
        for pt in poly.iter_mut() {
            *pt = [x + pt[0] * scale, y + pt[1] * scale];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_parses_into_closed_shapes_inside_its_box() {
        for d in [CHEVRON_DOWN, EYE, CHECK, FILE_DIFF, NO_ENTRY] {
            let polys = polygons(d, 1.0, 0.0, 0.0);
            assert!(!polys.is_empty());
            for p in polys.iter().flatten() {
                assert!(
                    (-0.01..=16.01).contains(&p[0]) && (-0.01..=16.01).contains(&p[1]),
                    "{p:?} in {d}"
                );
            }
        }
    }
}
