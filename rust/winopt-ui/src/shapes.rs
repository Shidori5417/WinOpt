use crate::{Canvas, Color, Rect};
use std::f32::consts::FRAC_PI_2;

impl Canvas {
    /// Fill a logical rectangle with a uniform corner radius in DIPs.
    pub fn rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        let [l, t, r, b] = rect;
        if !radius.is_finite() || !rect.iter().all(|x| x.is_finite()) || l >= r || t >= b {
            return;
        }
        if radius <= 0. {
            self.rect(rect, color);
            return;
        }
        let rad = radius.min((r - l) * 0.5).min((b - t) * 0.5);
        // Approximate constant chord error with a hard cap for oversized surfaces.
        let steps = ((rad.sqrt() * 1.6).ceil() as usize).clamp(3, 32);
        let (sin, cos) = (FRAC_PI_2 / steps as f32).sin_cos();
        let center = [l * 0.5 + r * 0.5, t * 0.5 + b * 0.5];
        let mut prev = [r, t + rad];
        self.vertices.reserve(12 * (steps + 1));
        // Restart each arc on its exact axis to avoid accumulated rotation error.
        for (origin, start, end) in [
            ([r - rad, b - rad], [r, b - rad], [r - rad, b]),
            ([l + rad, b - rad], [l + rad, b], [l, b - rad]),
            ([l + rad, t + rad], [l, t + rad], [l + rad, t]),
            ([r - rad, t + rad], [r - rad, t], [r, t + rad]),
        ] {
            if prev != start {
                self.triangle([center, prev, start], color);
            }
            prev = start;
            let [x, y] = origin;
            let (mut u, mut v) = (start[0] - x, start[1] - y);
            for _ in 1..steps {
                (u, v) = (u * cos - v * sin, u * sin + v * cos);
                let next = [x + u, y + v];
                self.triangle([center, prev, next], color);
                prev = next;
            }
            self.triangle([center, prev, end], color);
            prev = end;
        }
    }

    pub fn circle(&mut self, [x, y]: [f32; 2], radius: f32, color: Color) {
        self.rounded_rect(
            [x - radius, y - radius, x + radius, y + radius],
            radius,
            color,
        );
    }

    /// Draw a right or down disclosure mark inside a square of side `size`.
    pub fn chevron(&mut self, [x, y]: [f32; 2], size: f32, down: bool, color: Color) {
        if !size.is_finite() || size <= 0. {
            return;
        }
        let point = |u: f32, v: f32| {
            let (u, v) = if down { (-v, u) } else { (u, v) };
            [x + size * u, y + size * v]
        };
        // Shared tip edge keeps translucent strokes from blending twice at the join.
        let a = point(-0.35, -0.35);
        let b = point(-0.2, -0.5);
        let c = point(0.3, 0.);
        let d = point(-0.2, 0.5);
        let e = point(-0.35, 0.35);
        let f = point(0., 0.);
        for tri in [[a, b, c], [a, c, f], [f, c, d], [f, d, e]] {
            self.triangle(tri, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_fan_is_closed_and_bounded() {
        let mut c = Canvas::new(100., 100., false);
        c.circle([50., 50.], 50., [1.; 4]);
        let count = c.vertices.len();
        assert!(count >= 36);
        for i in (0..count).step_by(3) {
            let [x, y] = c.vertices[i + 1].pos;
            assert!((x.hypot(y) - 1.).abs() < 0.0001);
            assert_eq!(c.vertices[i + 2].pos, c.vertices[(i + 4) % count].pos);
        }
        c.reset();
        c.circle([0., 0.], 1e6, [1.; 4]);
        assert!(c.vertices.len() <= 32 * 12);
    }

    #[test]
    fn invalid_shapes_emit_nothing_and_zero_radius_preserves_rect() {
        let mut c = Canvas::new(100., 100., false);
        c.circle([0., 0.], -2., [1.; 4]);
        c.rounded_rect([0., 0., f32::INFINITY, 1.], 2., [1.; 4]);
        c.chevron([0., 0.], f32::NAN, true, [1.; 4]);
        assert!(c.vertices.is_empty());
        c.rounded_rect([0., 0., 10., 10.], 0., [1.; 4]);
        assert_eq!(c.vertices.len(), 6);
    }

    #[test]
    fn chevron_rotates_clockwise() {
        let mut c = Canvas::new(100., 100., false);
        for down in [false, true] {
            c.chevron([50., 50.], 12., down, [1.; 4]);
        }
        assert_eq!(c.vertices.len(), 24);
        for i in 0..12 {
            let [x, y] = c.vertices[i].pos;
            let [u, v] = c.vertices[i + 12].pos;
            assert!((u - y).abs() + (v + x).abs() < 1e-5);
        }
    }
}
