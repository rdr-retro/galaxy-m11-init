//! Path geometry for filled SVG shapes. Preserve subpaths and their winding
//! in user coordinates, before the viewport transform.
use std::f64::consts::{PI, TAU};

type Point = (f64, f64);
type Outline = Vec<(f32, f32)>;
const MAX_POINTS: usize = 32768;
const TOLERANCE: f64 = 0.1;

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn peek(&mut self) -> Option<u8> {
        while let Some((&c, rest)) = self.0.split_first() {
            if !c.is_ascii_whitespace() && c != b',' {
                return Some(c);
            }
            self.0 = rest;
        }
        None
    }

    fn take(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.0 = &self.0[1..];
        Some(c)
    }

    fn flag(&mut self) -> Option<bool> {
        // Arc flags can be adjacent to each other or the next coordinate.
        match self.take()? {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<f64> {
        self.peek()?;
        let s = self.0;
        let mut i = usize::from(matches!(s.first(), Some(b'+' | b'-')));
        while s.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if s.get(i) == Some(&b'.') {
            i += 1;
            while s.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        if matches!(s.get(i), Some(b'e' | b'E')) {
            i += 1;
            if matches!(s.get(i), Some(b'+' | b'-')) {
                i += 1;
            }
            while s.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        let v = std::str::from_utf8(&s[..i]).ok()?.parse::<f64>().ok()?;
        self.0 = &s[i..];
        (v.abs() <= 1e8).then_some(v)
    }

    fn point(&mut self, base: Point) -> Option<Point> {
        Some((base.0 + self.number()?, base.1 + self.number()?))
    }
}

#[derive(Default)]
struct Path {
    outlines: Vec<Outline>,
    current: Outline,
    used: usize,
}

impl Path {
    fn push(&mut self, p: Point) -> Option<()> {
        if self.used >= MAX_POINTS || !(p.0.abs() <= 1e9 && p.1.abs() <= 1e9) {
            return None;
        }
        self.used += 1;
        self.current.push((p.0 as f32, p.1 as f32));
        Some(())
    }

    fn finish(&mut self) {
        if self.current.first() == self.current.last() {
            self.current.pop();
        }
        if self.current.len() >= 3 {
            self.outlines.push(std::mem::take(&mut self.current));
        } else {
            self.current.clear();
        }
    }

    // Subdivision by de Casteljau keeps both endpoints exact. The two
    // controls' distance to the chord bounds the deviation of the curve.
    fn cubic(&mut self, a: Point, b: Point, c: Point, d: Point, depth: u8) -> Option<()> {
        let mid = |p: Point, q: Point| ((p.0 + q.0) * 0.5, (p.1 + q.1) * 0.5);
        let (x, y) = (d.0 - a.0, d.1 - a.1);
        let length2 = x * x + y * y;
        let close = |p: Point| {
            let (u, v) = (p.0 - a.0, p.1 - a.1);
            let t = if length2 > 0. {
                ((u * x + v * y) / length2).clamp(0., 1.)
            } else {
                0.
            };
            (u - t * x).hypot(v - t * y) <= TOLERANCE
        };
        if depth == 0 || close(b) && close(c) {
            return self.push(d);
        }
        let (ab, bc, cd) = (mid(a, b), mid(b, c), mid(c, d));
        let (left, right) = (mid(ab, bc), mid(bc, cd));
        let half = mid(left, right);
        self.cubic(a, ab, left, half, depth - 1)?;
        self.cubic(half, right, cd, d, depth - 1)
    }

    fn arc(&mut self, r: &mut Reader<'_>, start: Point, base: Point) -> Option<Point> {
        let (mut rx, mut ry) = (r.number()?.abs(), r.number()?.abs());
        let (sin, cos) = r.number()?.to_radians().sin_cos();
        let (large, sweep) = (r.flag()?, r.flag()?);
        let end = r.point(base)?;
        if end == start {
            return Some(end);
        }
        if rx < 1e-12 || ry < 1e-12 {
            self.push(end)?;
            return Some(end);
        }

        // Rotate the half-chord into local ellipse coordinates, then choose
        // the centre prescribed by the large-arc and sweep flags.
        let (dx, dy) = ((start.0 - end.0) * 0.5, (start.1 - end.1) * 0.5);
        let x = cos * dx + sin * dy;
        let y = cos * dy - sin * dx;
        let stretch = (x / rx).hypot(y / ry).max(1.);
        rx *= stretch;
        ry *= stretch;
        let (u, v) = (x / rx, y / ry);
        let norm = u * u + v * v;
        if norm == 0. {
            self.push(end)?;
            return Some(end);
        }
        let scale = (1. / norm - 1.).max(0.).sqrt() * if large == sweep { -1. } else { 1. };
        let (cx, cy) = (scale * v, -scale * u);
        let angle = (v - cy).atan2(u - cx);
        let mut delta = (-v - cy).atan2(-u - cx) - angle;
        if sweep && delta < 0. {
            delta += TAU
        }
        if !sweep && delta > 0. {
            delta -= TAU
        }
        let step = (2. * (1. - TOLERANCE / rx.max(ry)).clamp(0., 1.).acos()).min(PI / 4.);
        let steps = (delta.abs() / step).ceil().clamp(1., 1024.) as usize;
        for i in 1..steps {
            let (s, c) = (angle + delta * i as f64 / steps as f64).sin_cos();
            let (px, py) = ((c + cx) * rx, (s + cy) * ry);
            self.push((
                (start.0 + end.0) * 0.5 + cos * px - sin * py,
                (start.1 + end.1) * 0.5 + sin * px + cos * py,
            ))?;
        }
        self.push(end)?;
        Some(end)
    }

    fn read(&mut self, mut r: Reader<'_>) -> Option<()> {
        let zero = (0., 0.);
        let (mut pen, mut origin) = (zero, zero);
        let mut last_cubic = None;
        let mut last_quad = None;
        let mut command = 0;
        while let Some(next) = r.peek() {
            if next.is_ascii_alphabetic() {
                command = r.take()?;
            }
            let base = if command.is_ascii_lowercase() {
                pen
            } else {
                zero
            };
            let kind = command.to_ascii_uppercase();
            let mirror = |p: Point| (2. * pen.0 - p.0, 2. * pen.1 - p.1);
            let cubic = last_cubic.take();
            let quad = last_quad.take();
            if kind == b'M' {
                self.finish();
                pen = r.point(base)?;
                origin = pen;
                self.push(pen)?;
                command = if command == b'm' { b'l' } else { b'L' };
                continue;
            }
            if self.used == 0 {
                return None;
            }
            if kind == b'Z' {
                self.finish();
                pen = origin;
                command = 0;
                continue;
            }
            if self.current.is_empty() {
                self.push(pen)?;
            }
            match kind {
                b'L' => pen = r.point(base)?,
                b'H' => pen.0 = base.0 + r.number()?,
                b'V' => pen.1 = base.1 + r.number()?,
                b'C' | b'S' => {
                    let b = if kind == b'C' {
                        r.point(base)?
                    } else {
                        cubic.map_or(pen, mirror)
                    };
                    let c = r.point(base)?;
                    let end = r.point(base)?;
                    self.cubic(pen, b, c, end, 10)?;
                    last_cubic = Some(c);
                    pen = end;
                    continue;
                }
                b'Q' | b'T' => {
                    let q = if kind == b'Q' {
                        r.point(base)?
                    } else {
                        quad.map_or(pen, mirror)
                    };
                    let end = r.point(base)?;
                    let ctrl = |p: Point| ((p.0 + 2. * q.0) / 3., (p.1 + 2. * q.1) / 3.);
                    self.cubic(pen, ctrl(pen), ctrl(end), end, 10)?;
                    last_quad = Some(q);
                    pen = end;
                    continue;
                }
                b'A' => {
                    pen = self.arc(&mut r, pen, base)?;
                    continue;
                }
                _ => return None,
            }
            self.push(pen)?;
        }
        self.finish();
        Some(())
    }
}

/// Each vector is one filled subpath, implicitly closed by the drawing host.
/// Ignore an invalid trailing command without losing completed subpaths.
pub(super) fn polygons(d: &str) -> Vec<Vec<(f32, f32)>> {
    if d.len() > 512 * 1024 {
        return vec![];
    }
    let mut path = Path::default();
    let _ = path.read(Reader(d.as_bytes()));
    path.outlines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_repetitions_and_closure() {
        let p = polygons("M2 3h4v5H2zm1 1 4 0 0 4z");
        assert_eq!(p[0], [(2., 3.), (6., 3.), (6., 8.), (2., 8.)]);
        assert_eq!(p[1], [(3., 4.), (7., 4.), (7., 8.)]);
    }
    #[test]
    fn reflection_and_implicit_separators() {
        let p = polygons("M0,0q2-4 4 0t4 0C8 4 9 4 10 0s2-4 3 0L1e1.5");
        assert!(p[0].contains(&(2., -2.)));
        assert!(p[0].contains(&(6., 2.)));
        assert!(p[0].contains(&(13., 0.)));
        assert_eq!(p[0].last(), Some(&(10., 0.5)));
    }
    #[test]
    fn arcs_and_limits() {
        let p = polygons("M0 0a5 5 0 0110 0A5 5 0 0 1 0 0Z");
        assert!(p[0].iter().any(|pt| pt.1 > 4.8));
        assert!(p[0].iter().any(|pt| pt.1 < -4.8));
        for s in [
            "M0",
            "Qb",
            "M1 1z3",
            "m0 0a3 3 1 2 3",
            "M0 0L1 3?",
            "M1e999 0",
        ] {
            assert!(polygons(s).is_empty());
        }
        let s = format!("M0 0{}", "h1v2h-1v-2".repeat(9000));
        assert!(polygons(&s).iter().map(Vec::len).sum::<usize>() <= MAX_POINTS);
    }
}
