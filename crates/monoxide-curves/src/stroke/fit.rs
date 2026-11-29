//! Fit one side of a stroke with endpoint Hermite cubics. Both numeric and
//! symbolic points use the same probes, split limits and line classification.
use kurbo::{CubicBez, ParamCurve, Point, Vec2};

use crate::CubicSegment;

pub trait FitPoint: Copy {
    type Velocity;
    fn displaced(self, derivative: Self::Velocity, dt: f64) -> Self;
    fn lerp(self, end: Self, t: f64) -> Self;
    fn cubic(controls: [Self; 4], t: f64) -> Self;
    fn farther_than(self, other: Self, tolerance: f64) -> bool;
    fn nearer_than(self, other: Self, tolerance: f64) -> bool;
}

impl FitPoint for Point {
    type Velocity = Vec2;

    fn displaced(self, derivative: Vec2, dt: f64) -> Self {
        self + derivative * dt
    }

    fn lerp(self, end: Self, t: f64) -> Self {
        self.lerp(end, t)
    }

    fn cubic([a, b, c, d]: [Self; 4], t: f64) -> Self {
        CubicBez::new(a, b, c, d).eval(t)
    }

    fn farther_than(self, other: Self, tolerance: f64) -> bool {
        self.distance(other) > tolerance
    }

    fn nearer_than(self, other: Self, tolerance: f64) -> bool {
        self.distance(other) < tolerance
    }
}

/// Append the fitted line or cubic pieces in increasing parameter order.
pub fn fit_edge<P: FitPoint>(
    sample: impl Fn(f64) -> (P, P::Velocity),
    out: &mut Vec<CubicSegment<P>>,
) {
    fn visit<P: FitPoint>(
        sample: &impl Fn(f64) -> (P, P::Velocity),
        t0: f64,
        t1: f64,
        depth: u8,
        out: &mut Vec<CubicSegment<P>>,
    ) {
        let (p0, v0) = sample(t0);
        let (p1, v1) = sample(t1);
        let dt = t1 - t0;
        let c1 = p0.displaced(v0, dt / 3.);
        let c2 = p1.displaced(v1, -(dt / 3.));
        if depth < 16
            && [0.25, 0.5, 0.75].into_iter().any(|u| {
                P::cubic([p0, c1, c2, p1], u)
                    .farther_than(sample(t0 + dt * u).0, super::offset::ACCURACY)
            })
        {
            let mid = t0.midpoint(t1);
            visit(sample, t0, mid, depth + 1, out);
            visit(sample, mid, t1, depth + 1, out);
        } else if c1.nearer_than(p0.lerp(p1, 1. / 3.), super::offset::ACCURACY * 0.1)
            && c2.nearer_than(p0.lerp(p1, 2. / 3.), super::offset::ACCURACY * 0.1)
        {
            out.push(CubicSegment::Line(p1));
        } else {
            out.push(CubicSegment::Curve(c1, c2, p1));
        }
    }
    visit(&sample, 0., 1., 0, out);
}
