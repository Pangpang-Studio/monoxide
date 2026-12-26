//! Offsetting a single bezier segment by a distance that may vary along it.
//!
//! Constant offsets are delegated to [`kurbo::offset::offset_cubic`]. Varying
//! offsets are approximated with [`kurbo::fit_to_bezpath`], using the offset
//! curve as a [`ParamCurveFit`] source.

use std::{array, ops::Range};

use kurbo::{
    BezPath, CubicBez, CurveFitSample, Line, ParamCurve, ParamCurveArclen, ParamCurveDeriv,
    ParamCurveFit, PathEl, PathSeg, Point, QuadBez, Vec2, fit_to_bezpath,
    offset::offset_cubic as draw_cubic_const,
};

/// A cubic Hermite interpolant over `t` in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hermite {
    /// The value at `t = 0`.
    pub p0: f64,
    /// The value at `t = 1`.
    pub p1: f64,
    /// The derivative with respect to `t` at `t = 0`.
    pub m0: f64,
    /// The derivative with respect to `t` at `t = 1`.
    pub m1: f64,
}

impl Hermite {
    pub const fn const_(v: f64) -> Self {
        Self {
            p0: v,
            p1: v,
            m0: 0.,
            m1: 0.,
        }
    }

    pub const fn is_const(&self) -> bool {
        self.p0 == self.p1 && self.m0 == 0. && self.m1 == 0.
    }

    pub fn eval(&self, t: f64) -> f64 {
        let (t2, t3) = (t * t, t * t * t);
        (2. * t3 - 3. * t2 + 1.) * self.p0 + (t3 - 2. * t2 + t) * self.m0
            - (2. * t3 - 3. * t2) * self.p1
            + (t3 - t2) * self.m1
    }

    pub fn deriv(&self, t: f64) -> f64 {
        let t2 = t * t;
        6. * (t2 - t) * self.p0 + (3. * t2 - 4. * t + 1.) * self.m0 - 6. * (t2 - t) * self.p1
            + (3. * t2 - 2. * t) * self.m1
    }

    /// The Bézier control values of this interpolant.
    fn bezier(&self) -> [f64; 4] {
        [
            self.p0,
            self.p0 + self.m0 / 3.,
            self.p1 - self.m1 / 3.,
            self.p1,
        ]
    }

    /// Restricts the interpolant to `[a, b]`, reparametrized to `[0, 1]`.
    pub fn restrict(&self, a: f64, b: f64) -> Self {
        let dt = b - a;
        Self {
            p0: self.eval(a),
            p1: self.eval(b),
            m0: self.deriv(a) * dt,
            m1: self.deriv(b) * dt,
        }
    }
}

/// The signed offset is the product of two independently interpolated
/// quantities. Subtract one from alignment for the right edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OffsetProfile {
    pub width: Hermite,
    pub alignment: Hermite,
    /// Only varying profiles need a distance parameter.
    pub length: f64,
}

impl OffsetProfile {
    pub const TOLERANCE: f64 = 1e-5;

    pub const fn uniform(width: f64, alignment: f64) -> Self {
        Self {
            width: Hermite::const_(width),
            alignment: Hermite::const_(alignment),
            length: 0.,
        }
    }

    pub fn right(mut self) -> Self {
        self.alignment.p0 -= 1.;
        self.alignment.p1 -= 1.;
        self
    }

    fn is_const(&self) -> bool {
        self.width.is_const() && self.alignment.is_const()
    }

    pub fn normal(&self, u: f64) -> f64 {
        self.width.eval(u) * self.alignment.eval(u)
    }

    fn derivative(&self, u: f64) -> f64 {
        self.width.deriv(u) * self.alignment.eval(u) + self.width.eval(u) * self.alignment.deriv(u)
    }

    pub fn applied_seg_start(&self, seg: &PathSeg) -> Point {
        seg.start() + self.normal(0.) * seg.tangents().0.turn_90()
    }

    /// Appends the offset of `seg` to `out`, whose current point must be the
    /// start of the offset curve, i.e. [`Self::applied_seg_start`] of `seg`.
    pub fn draw(&self, seg: PathSeg, out: &mut BezPath) {
        match seg {
            PathSeg::Line(line) => self.draw_line(line, out),
            PathSeg::Cubic(c) if is_degenerate(&c) => {
                self.draw_line(Line::new(c.p0, c.p3), out);
            }
            PathSeg::Cubic(c) => self.draw_cubic(c, out),
            PathSeg::Quad(q) => self.draw(PathSeg::Cubic(q.raise()), out),
        }
    }

    fn draw_line(&self, line: Line, out: &mut BezPath) {
        let chord = line.p1 - line.p0;
        let n = chord.normalize().turn_90();
        if self.is_const() {
            out.line_to(line.p1 + self.normal(1.) * n);
        } else if self.width.is_const() || self.alignment.is_const() {
            // With one constant factor the product is still an exact cubic.
            let w = self.width.bezier();
            let a = self.alignment.bezier();
            let [_c0, c1, c2, c3] =
                array::from_fn(|i| line.p0 + chord * (i as f64 / 3.) + w[i] * a[i] * n);
            out.curve_to(c1, c2, c3);
        } else {
            // The product of two cubics can have degree six.
            self.draw_cubic(
                CubicBez::new(line.p0, line.eval(1. / 3.), line.eval(2. / 3.), line.p1),
                out,
            );
        }
    }

    fn draw_cubic(&self, c: CubicBez, out: &mut BezPath) {
        let path = if self.is_const() {
            let mut path = BezPath::new();
            draw_cubic_const(c, self.normal(0.), Self::TOLERANCE, &mut path);
            path
        } else {
            let src = VaryingOffset {
                c,
                d: c.deriv(),
                profile: *self,
            };
            fit_to_bezpath(&src, Self::TOLERANCE)
        };
        out.extend(path.iter().filter(|el| !matches!(el, PathEl::MoveTo(_))));
    }
}

const DEGENERATE_EPS: f64 = 1e-12;

pub trait SegExt {
    /// Unit tangents at both ends. Falls back to the chord direction when the
    /// derivative vanishes.
    fn tangents(&self) -> (Vec2, Vec2);
}

impl SegExt for PathSeg {
    fn tangents(&self) -> (Vec2, Vec2) {
        let (t_in, t_out) = match self {
            PathSeg::Line(l) => (l.p1 - l.p0, l.p1 - l.p0),
            PathSeg::Quad(q) => (q.p1 - q.p0, q.p2 - q.p1),
            PathSeg::Cubic(c) => {
                let gate = |v: Vec2| (v.hypot() > DEGENERATE_EPS).then_some(v);
                (
                    gate(c.p1 - c.p0)
                        .or_else(|| gate(c.p2 - c.p0))
                        .unwrap_or_else(|| c.p3 - c.p0),
                    gate(c.p3 - c.p2)
                        .or_else(|| gate(c.p3 - c.p1))
                        .unwrap_or_else(|| c.p3 - c.p0),
                )
            }
        };

        (t_in.normalize(), t_out.normalize())
    }
}

/// The offset curve of a cubic, as a source for [`fit_to_bezpath`].
struct VaryingOffset {
    c: CubicBez,
    /// The derivative of `c`.
    d: QuadBez,
    profile: OffsetProfile,
}

/// The local frame of the source curve at some `t`.
struct Frame {
    /// The derivative of the source.
    deriv: Vec2,
    /// Unit tangent.
    t: Vec2,
    /// `d(theta) / d(t)`, the turning rate of the source tangent.
    turn: f64,
    u: f64,
}

impl VaryingOffset {
    fn frame(&self, t: f64) -> Frame {
        let u = if self.profile.is_const() || t == 0. || t == 1. {
            t
        } else {
            self.c.subsegment(0.0..t).arclen(1e-7) / self.profile.length
        };
        let deriv = self.d.eval(t).to_vec2();
        let speed2 = deriv.hypot2();

        if speed2 < DEGENERATE_EPS * DEGENERATE_EPS {
            return Frame {
                deriv,
                t: (self.c.p3 - self.c.p0).normalize(),
                turn: 0.,
                u,
            };
        }

        let dd = self.d.deriv().eval(t).to_vec2();
        Frame {
            deriv,
            t: deriv / speed2.sqrt(),
            turn: deriv.cross(dd) / speed2,
            u,
        }
    }

    fn point(&self, t: f64, f: &Frame) -> Point {
        self.c.eval(t) + self.profile.normal(f.u) * f.t.turn_90()
    }

    /// Differentiate C + d N in the tangent and normal frame, with
    /// du/dt = speed / length for the normalized arc length u.
    fn deriv_tn(&self, f: &Frame) -> (f64, f64) {
        let u = f.u;
        let speed = f.deriv.hypot();
        (
            speed - f.turn * self.profile.normal(u),
            self.profile.derivative(u) * speed / self.profile.length,
        )
    }

    /// The component of the offset derivative along the source tangent. A sign
    /// change of this means the offset curve reverses, i.e. has a cusp (or a
    /// very sharp turn).
    fn cusp_value(&self, t: f64) -> f64 {
        self.deriv_tn(&self.frame(t)).0
    }

    fn deriv_at(&self, f: &Frame) -> Vec2 {
        let (dt, dn) = self.deriv_tn(f);
        dt * f.t + dn * f.t.turn_90()
    }
}

impl ParamCurveFit for VaryingOffset {
    fn sample_pt_tangent(&self, t: f64, sign: f64) -> CurveFitSample {
        let f = self.frame(t);
        let p = self.point(t, &f);
        let mut tangent = self.deriv_at(&f);
        if tangent.hypot() < 1e-9 {
            // At a cusp, look at which side of it we are asked about.
            let t1 = (t + sign.signum() * 1e-6).clamp(0., 1.);
            tangent = match self.deriv_at(&self.frame(t1)) {
                d if d.hypot() >= 1e-12 => d,
                _ => f.t * self.cusp_value(t1),
            }
        }
        CurveFitSample { p, tangent }
    }

    fn sample_pt_deriv(&self, t: f64) -> (Point, Vec2) {
        let f = self.frame(t);
        (self.point(t, &f), self.deriv_at(&f))
    }

    fn break_cusp(&self, range: Range<f64>) -> Option<f64> {
        const SAMPLES: usize = 32;
        let step = (range.end - range.start) / SAMPLES as f64;
        let margin = step * 1e-3;
        let mut prev_t = range.start;
        let mut prev = self.cusp_value(prev_t);
        for i in 1..=SAMPLES {
            let prev_sig = prev.signum();
            let t = range.start + step * i as f64;
            let curr = self.cusp_value(t);
            if prev * curr < 0. {
                let (mut a, mut b) = (prev_t, t);
                let mut m = 0.;
                for _ in 0..50 {
                    m = a.midpoint(b);
                    if self.cusp_value(m).signum() == prev_sig {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                if range.start + margin < m && m < range.end - margin {
                    return Some(m);
                }
            }
            prev_t = t;
            prev = curr;
        }
        None
    }
}

fn is_degenerate(c: &CubicBez) -> bool {
    // All control points collinear *and* no turning back: kurbo's offset does
    // not handle these, but they are equivalent to a line.
    let chord = c.p3 - c.p0;
    let len = chord.hypot();
    if len < DEGENERATE_EPS {
        return false;
    }

    let u = chord / len;
    let scale = len.max((c.p1 - c.p0).hypot()).max((c.p3 - c.p2).hypot());

    let collinear = |p: Point| (p - c.p0).cross(u).abs() <= 1e-9 * scale;
    let same_side = |v: Vec2| v.dot(u) >= 0.;

    collinear(c.p1)
        && collinear(c.p2)
        && same_side(c.p1 - c.p0)
        && same_side(c.p3 - c.p2)
        && same_side(c.p2 - c.p1)
}

#[cfg(test)]
mod tests {
    use kurbo::{ParamCurveNearest, Shape};

    use super::*;

    fn s_curve() -> CubicBez {
        CubicBez::new((0.0, 0.0), (0.6, 0.6), (0.4, -0.5), (1.0, 0.1))
    }

    fn fitted(seg: PathSeg, profile: &OffsetProfile) -> BezPath {
        let mut path = BezPath::new();
        path.move_to(profile.applied_seg_start(&seg));
        profile.draw(seg, &mut path);
        path
    }

    /// The farthest any point of the ideal offset curve is from the fitted
    /// path.
    fn max_deviation(c: CubicBez, profile: &OffsetProfile, path: &BezPath) -> f64 {
        let src = VaryingOffset {
            c,
            d: c.deriv(),
            profile: *profile,
        };
        (0..=200)
            .map(|i| {
                let t = f64::from(i) / 200.0;
                let target = src.point(t, &src.frame(t));
                path.segments()
                    .map(|s| s.nearest(target, 1e-9).distance_sq)
                    .fold(f64::INFINITY, f64::min)
                    .sqrt()
            })
            .fold(0.0, f64::max)
    }

    const TOL: f64 = OffsetProfile::TOLERANCE;

    #[test]
    fn constant_offset_stays_at_distance() {
        let c = s_curve();
        let profile = OffsetProfile::uniform(0.05, 1.);
        let path = fitted(PathSeg::Cubic(c), &profile);
        assert!(max_deviation(c, &profile, &path) < 2.0 * TOL);
        for seg in path.segments() {
            for i in 0..=10 {
                let p = seg.eval(f64::from(i) / 10.0);
                let dist = c.nearest(p, 1e-9).distance_sq.sqrt();
                assert!((dist - 0.05).abs() < 2.0 * TOL, "{dist}");
            }
        }
    }

    #[test]
    fn varying_offset_follows_profile() {
        let c = s_curve();
        let profile = OffsetProfile {
            width: Hermite {
                p0: 0.02,
                p1: -0.06,
                m0: 0.0,
                m1: 0.1,
            },
            alignment: Hermite::const_(1.),
            length: c.arclen(1e-7),
        };
        let path = fitted(PathSeg::Cubic(c), &profile);
        assert!(max_deviation(c, &profile, &path) < 2.0 * TOL);
        let end = c.p3 + profile.normal(1.) * PathSeg::Cubic(c).tangents().1.turn_90();
        assert!((path.segments().last().unwrap().end() - end).hypot() < 1e-9);
    }

    #[test]
    fn offset_beyond_curvature_radius_stays_bounded() {
        // A tight bend whose radius of curvature is smaller than the offset.
        let c = CubicBez::new((0.0, 0.0), (0.3, 0.0), (0.3, 0.1), (0.0, 0.1));
        let profile = OffsetProfile {
            width: Hermite {
                p0: 0.1,
                p1: 0.12,
                m0: 0.0,
                m1: 0.0,
            },
            alignment: Hermite::const_(1.),
            length: c.arclen(1e-7),
        };
        let path = fitted(PathSeg::Cubic(c), &profile);
        assert!(path.is_finite());
        assert!(max_deviation(c, &profile, &path) < 4.0 * TOL);
        assert!(path.bounding_box().area() < 1.0);
    }

    #[test]
    fn varying_offset_of_line_is_exact() {
        let line = Line::new((0.0, 0.0), (1.0, 0.0));
        let profile = OffsetProfile {
            width: Hermite {
                p0: 0.1,
                p1: 0.3,
                m0: 0.0,
                m1: 0.0,
            },
            alignment: Hermite::const_(1.),
            length: 1.,
        };
        let path = fitted(PathSeg::Line(line), &profile);
        let seg = path.segments().next().unwrap();
        for i in 0..=10 {
            let t = f64::from(i) / 10.0;
            let p = seg.eval(t);
            assert!((p.y - profile.normal(t)).abs() < 1e-12);
            assert!((p.x - t).abs() < 1e-12);
        }
    }
}
