//! Pixel coordinates: origin at the top left of the input image, x to the
//! right, y downwards.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// Four corners, clockwise from the local top left.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quad(pub [Point; 4]);

impl Quad {
    pub fn from_rect(left: f64, top: f64, width: f64, height: f64) -> Self {
        let p = |x, y| Point { x, y };
        Self([
            p(left, top),
            p(left + width, top),
            p(left + width, top + height),
            p(left, top + height),
        ])
    }

    /// Axis-aligned bounds as `(left, top, right, bottom)`.
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        self.0.iter().fold(
            (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
            |(l, t, r, b), p| (l.min(p.x), t.min(p.y), r.max(p.x), b.max(p.y)),
        )
    }

    /// Length of the local top edge.
    pub fn width(&self) -> f64 {
        dist(self.0[0], self.0[1])
    }

    /// Length of the local left edge.
    pub fn height(&self) -> f64 {
        dist(self.0[0], self.0[3])
    }

    /// Point at fraction `u` across and `v` down.
    pub fn at(&self, u: f64, v: f64) -> Point {
        let [tl, tr, br, bl] = self.0;
        let lerp = |a: Point, b: Point, t: f64| Point {
            x: a.x + (b.x - a.x) * t,
            y: a.y + (b.y - a.y) * t,
        };
        lerp(lerp(tl, tr, u), lerp(bl, br, u), v)
    }

    pub fn is_finite(&self) -> bool {
        self.0.iter().all(|p| p.x.is_finite() && p.y.is_finite())
    }
}

fn dist(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Affine transform `x' = a*x + b*y + c`, `y' = d*x + e*y + f`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform(pub [f64; 6]);

impl Transform {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);

    pub fn scale(sx: f64, sy: f64) -> Self {
        Self([sx, 0.0, 0.0, 0.0, sy, 0.0])
    }

    /// Rotate counter-clockwise on screen by `radians` about the origin.
    pub fn rotate(radians: f64) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self([cos, sin, 0.0, -sin, cos, 0.0])
    }

    /// Turn an image of `width` x `height` by `quarters` quarter turns
    /// clockwise, keeping coordinates positive.
    pub fn quarter_turns_cw(quarters: u8, width: f64, height: f64) -> Self {
        match quarters % 4 {
            1 => Self::rotate90_cw(height),
            2 => Self([-1.0, 0.0, width, 0.0, -1.0, height]),
            3 => Self([0.0, 1.0, 0.0, -1.0, 0.0, width]),
            _ => Self::IDENTITY,
        }
    }

    /// Rotate an image of the given height by 90 degrees clockwise.
    pub fn rotate90_cw(height: f64) -> Self {
        Self([0.0, -1.0, height, 1.0, 0.0, 0.0])
    }

    pub fn apply(&self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point {
            x: a * p.x + b * p.y + c,
            y: d * p.x + e * p.y + f,
        }
    }

    pub fn apply_quad(&self, q: Quad) -> Quad {
        Quad(q.0.map(|p| self.apply(p)))
    }

    /// This transform followed by `next`.
    pub fn then(&self, next: &Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = next.0;
        Self([
            g * a + h * d,
            g * b + h * e,
            g * c + h * f + i,
            j * a + k * d,
            j * b + k * e,
            j * c + k * f + l,
        ])
    }

    /// `None` if the transform is not invertible.
    pub fn inverse(&self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * e - b * d;
        if !det.is_finite() || det.abs() < 1e-12 {
            return None;
        }
        let (ia, ib, id, ie) = (e / det, -b / det, -d / det, a / det);
        Some(Self([
            ia,
            ib,
            -(ia * c + ib * f),
            id,
            ie,
            -(id * c + ie * f),
        ]))
    }
}
