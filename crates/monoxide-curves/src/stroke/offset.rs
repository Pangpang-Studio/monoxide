//! Offsetting a single bezier segment by a distance that may vary along it.
//!
//! Constant offsets are delegated to [`kurbo::offset::offset_cubic`]. Varying
//! offsets are approximated with [`kurbo::fit_to_bezpath`], using the offset
//! curve as a [`ParamCurveFit`] source.

use std::ops::Range;

use kurbo::{
    BezPath, CubicBez, CurveFitSample, Line, ParamCurve, ParamCurveDeriv, ParamCurveFit, PathEl,
    PathSeg, Point, Vec2, fit_to_bezpath, offset::offset_cubic,
};

/// A cubic Hermite interpolant over `t` in `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hermite {
    pub p0: f64,
    pub p1: f64,
    /// The derivative with respect to `t` at `t = 0`.
    pub m0: f64,
    /// The derivative with respect to `t` at `t = 1`.
    pub m1: f64,
}

impl Hermite {
    pub const ZERO: Self = Self::constant(0.0);

    pub const fn constant(v: f64) -> Self {
        Self {
            p0: v,
            p1: v,
            m0: 0.0,
            m1: 0.0,
        }
    }

    pub fn is_constant(&self) -> bool {
        self.p0 == self.p1 && self.m0 == 0.0 && self.m1 == 0.0
    }

    pub fn eval(&self, t: f64) -> f64 {
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * self.p0
            + (t3 - 2.0 * t2 + t) * self.m0
            + (-2.0 * t3 + 3.0 * t2) * self.p1
            + (t3 - t2) * self.m1
    }

    pub fn deriv(&self, t: f64) -> f64 {
        let t2 = t * t;
        (6.0 * t2 - 6.0 * t) * self.p0
            + (3.0 * t2 - 4.0 * t + 1.0) * self.m0
            + (-6.0 * t2 + 6.0 * t) * self.p1
            + (3.0 * t2 - 2.0 * t) * self.m1
    }

    /// The Bézier control values of this interpolant.
    fn bezier(&self) -> [f64; 4] {
        [
            self.p0,
            self.p0 + self.m0 / 3.0,
            self.p1 - self.m1 / 3.0,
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

/// Where the offset curve lies relative to its source, in the frame of the
/// source's unit tangent `T` and left normal `N`. That is, the offset curve is
///
/// ```plaintext
/// P(t) = C(t) + normal(t) * N(t) + shift(t) * T(t)
/// ```
///
/// A positive `normal` is on the left side of the source curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OffsetProfile {
    pub normal: Hermite,
    pub shift: Hermite,
}

impl OffsetProfile {
    pub const fn constant(normal: f64) -> Self {
        Self {
            normal: Hermite::constant(normal),
            shift: Hermite::ZERO,
        }
    }

    pub fn is_constant(&self) -> bool {
        self.normal.is_constant() && self.shift.is_zero()
    }
}

impl Hermite {
    fn is_zero(&self) -> bool {
        *self == Self::ZERO
    }
}

/// The tolerance to use for the cubic fitting of offset curves.
pub const OFFSET_TOLERANCE: f64 = 1e-4;

const DEGENERATE_EPS: f64 = 1e-12;

/// Appends the offset of `seg` to `out`, whose current point must be the start
/// of the offset curve, i.e. [`offset_start`] of `seg`.
pub fn offset_segment(seg: PathSeg, profile: &OffsetProfile, tolerance: f64, out: &mut BezPath) {
    match seg {
        PathSeg::Line(line) => offset_line(line, profile, out),
        PathSeg::Cubic(c) if is_degenerate(&c) => {
            offset_line(Line::new(c.p0, c.p3), profile, out);
        }
        PathSeg::Cubic(c) => offset_cubic_varying(c, profile, tolerance, out),
        PathSeg::Quad(q) => offset_segment(PathSeg::Cubic(q.raise()), profile, tolerance, out),
    }
}

/// The first point of the offset curve of `seg`.
pub fn offset_start(seg: PathSeg, profile: &OffsetProfile) -> Point {
    let (t0, _) = seg.tangents_or_chord();
    let (n, s) = (profile.normal.p0, profile.shift.p0);
    seg.start() + n * t0.turn_90() + s * t0
}

/// The last point of the offset curve of `seg`.
pub fn offset_end(seg: PathSeg, profile: &OffsetProfile) -> Point {
    let (_, t1) = seg.tangents_or_chord();
    let (n, s) = (profile.normal.p1, profile.shift.p1);
    seg.end() + n * t1.turn_90() + s * t1
}

/// Unit tangents at both ends of a segment. Falls back to the chord direction
/// when the derivative vanishes.
pub fn unit_tangents(seg: PathSeg) -> (Vec2, Vec2) {
    seg.tangents_or_chord()
}

trait SegExt {
    fn tangents_or_chord(&self) -> (Vec2, Vec2);
}

impl SegExt for PathSeg {
    fn tangents_or_chord(&self) -> (Vec2, Vec2) {
        let chord = self.end() - self.start();
        let chord = if chord.hypot2() > 0.0 {
            chord.normalize()
        } else {
            Vec2::new(1.0, 0.0)
        };
        let unit = |v: Vec2| {
            if v.hypot() > DEGENERATE_EPS {
                v.normalize()
            } else {
                chord
            }
        };
        match self {
            PathSeg::Line(_) => (chord, chord),
            PathSeg::Cubic(c) => {
                let (d0, d1) = (c.p1 - c.p0, c.p3 - c.p2);
                // Handle degenerate tangents like `PathSeg::tangents` does.
                let d0 = if d0.hypot() > DEGENERATE_EPS {
                    d0
                } else if (c.p2 - c.p0).hypot() > DEGENERATE_EPS {
                    c.p2 - c.p0
                } else {
                    c.p3 - c.p0
                };
                let d1 = if d1.hypot() > DEGENERATE_EPS {
                    d1
                } else if (c.p3 - c.p1).hypot() > DEGENERATE_EPS {
                    c.p3 - c.p1
                } else {
                    c.p3 - c.p0
                };
                (unit(d0), unit(d1))
            }
            PathSeg::Quad(q) => {
                let (d0, d1) = (q.p1 - q.p0, q.p2 - q.p1);
                (unit(d0), unit(d1))
            }
        }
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
    collinear(c.p1)
        && collinear(c.p2)
        && (c.p1 - c.p0).dot(u) >= 0.0
        && (c.p3 - c.p2).dot(u) >= 0.0
        && (c.p2 - c.p1).dot(u) >= 0.0
}

/// A line offset by a profile is an exact cubic: every term is a cubic
/// polynomial.
fn offset_line(line: Line, profile: &OffsetProfile, out: &mut BezPath) {
    let chord = line.p1 - line.p0;
    let (t, n) = if chord.hypot() > DEGENERATE_EPS {
        let t = chord.normalize();
        (t, t.turn_90())
    } else {
        (Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0))
    };
    let (dn, ds) = (profile.normal.bezier(), profile.shift.bezier());
    let ctrl: [Point; 4] =
        std::array::from_fn(|i| line.p0 + chord * (i as f64 / 3.0) + dn[i] * n + ds[i] * t);
    if profile.is_constant() {
        out.line_to(ctrl[3]);
    } else {
        out.curve_to(ctrl[1], ctrl[2], ctrl[3]);
    }
}

fn offset_cubic_varying(c: CubicBez, profile: &OffsetProfile, tolerance: f64, out: &mut BezPath) {
    if profile.normal.is_constant() && profile.shift.is_zero() {
        let mut tmp = BezPath::new();
        offset_cubic(c, profile.normal.p0, tolerance, &mut tmp);
        out.extend(
            tmp.elements()
                .iter()
                .copied()
                .filter(|el| !matches!(el, PathEl::MoveTo(_))),
        );
        return;
    }
    let source = VaryingOffset {
        c,
        d: c.deriv(),
        profile: *profile,
    };
    let fitted = fit_to_bezpath(&source, tolerance);
    out.extend(
        fitted
            .elements()
            .iter()
            .copied()
            .filter(|el| !matches!(el, PathEl::MoveTo(_))),
    );
}

/// The offset curve of a cubic, as a source for [`fit_to_bezpath`].
struct VaryingOffset {
    c: CubicBez,
    /// The derivative of `c`.
    d: kurbo::QuadBez,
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
}

impl VaryingOffset {
    fn frame(&self, t: f64) -> Frame {
        let deriv = self.d.eval(t).to_vec2();
        let speed2 = deriv.hypot2();
        if speed2 < DEGENERATE_EPS * DEGENERATE_EPS {
            let chord = self.c.p3 - self.c.p0;
            let unit = if chord.hypot() > DEGENERATE_EPS {
                chord.normalize()
            } else {
                Vec2::new(1.0, 0.0)
            };
            return Frame {
                deriv,
                t: unit,
                turn: 0.0,
            };
        }
        let dd = self.d.deriv().eval(t).to_vec2();
        Frame {
            deriv,
            t: deriv / speed2.sqrt(),
            turn: deriv.cross(dd) / speed2,
        }
    }

    fn point(&self, t: f64, f: &Frame) -> Point {
        self.c.eval(t)
            + self.profile.normal.eval(t) * f.t.turn_90()
            + self.profile.shift.eval(t) * f.t
    }

    /// The derivative of the offset curve, in the `(T, N)` frame.
    fn deriv_tn(&self, t: f64, f: &Frame) -> (f64, f64) {
        let (n, s) = (self.profile.normal.eval(t), self.profile.shift.eval(t));
        let (dn, ds) = (self.profile.normal.deriv(t), self.profile.shift.deriv(t));
        (f.deriv.hypot() - f.turn * n + ds, dn + f.turn * s)
    }

    /// The component of the offset derivative along the source tangent. A
    /// sign change of this means the offset curve reverses, i.e. has a cusp
    /// (or a very sharp turn).
    fn cusp_value(&self, t: f64) -> f64 {
        let f = self.frame(t);
        self.deriv_tn(t, &f).0
    }

    fn deriv_at(&self, t: f64) -> Vec2 {
        let f = self.frame(t);
        let (dt, dn) = self.deriv_tn(t, &f);
        dt * f.t + dn * f.t.turn_90()
    }
}

impl ParamCurveFit for VaryingOffset {
    fn sample_pt_tangent(&self, t: f64, sign: f64) -> CurveFitSample {
        let f = self.frame(t);
        let p = self.point(t, &f);
        let mut tangent = self.deriv_at(t);
        if tangent.hypot() < 1e-9 {
            // At a cusp, look at which side of it we are asked about.
            const EPS: f64 = 1e-6;
            tangent = self.deriv_at((t + sign.signum() * EPS).clamp(0.0, 1.0));
            if tangent.hypot() < 1e-12 {
                tangent = f.t * self.cusp_value((t + sign.signum() * EPS).clamp(0.0, 1.0));
            }
        }
        CurveFitSample { p, tangent }
    }

    fn sample_pt_deriv(&self, t: f64) -> (Point, Vec2) {
        let f = self.frame(t);
        (self.point(t, &f), self.deriv_at(t))
    }

    fn break_cusp(&self, range: Range<f64>) -> Option<f64> {
        const SAMPLES: usize = 32;
        let step = (range.end - range.start) / SAMPLES as f64;
        let margin = step * 1e-3;
        let mut prev_t = range.start;
        let mut prev = self.cusp_value(prev_t);
        for i in 1..=SAMPLES {
            let t = range.start + step * i as f64;
            let cur = self.cusp_value(t);
            if prev * cur < 0.0 {
                let (mut a, mut b) = (prev_t, t);
                let sa = prev.signum();
                for _ in 0..50 {
                    let m = 0.5 * (a + b);
                    if self.cusp_value(m).signum() == sa {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                let root = 0.5 * (a + b);
                if root > range.start + margin && root < range.end - margin {
                    return Some(root);
                }
            }
            prev_t = t;
            prev = cur;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use kurbo::{ParamCurveNearest, Shape};

    use super::*;

    const TOL: f64 = OFFSET_TOLERANCE;

    fn s_curve() -> CubicBez {
        CubicBez::new((0.0, 0.0), (0.6, 0.6), (0.4, -0.5), (1.0, 0.1))
    }

    fn fitted(seg: PathSeg, profile: &OffsetProfile) -> BezPath {
        let mut path = BezPath::new();
        path.move_to(offset_start(seg, profile));
        offset_segment(seg, profile, TOL, &mut path);
        path
    }

    /// The farthest any point of the ideal offset curve is from the fitted path.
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

    #[test]
    fn constant_offset_stays_at_distance() {
        let c = s_curve();
        let profile = OffsetProfile::constant(0.05);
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
            normal: Hermite {
                p0: 0.02,
                p1: -0.06,
                m0: 0.0,
                m1: 0.1,
            },
            shift: Hermite::constant(0.03),
        };
        let path = fitted(PathSeg::Cubic(c), &profile);
        assert!(max_deviation(c, &profile, &path) < 2.0 * TOL);
        let end = offset_end(PathSeg::Cubic(c), &profile);
        assert!((path.segments().last().unwrap().end() - end).hypot() < 1e-9);
    }

    #[test]
    fn offset_beyond_curvature_radius_stays_bounded() {
        // A tight bend whose radius of curvature is smaller than the offset.
        let c = CubicBez::new((0.0, 0.0), (0.3, 0.0), (0.3, 0.1), (0.0, 0.1));
        let profile = OffsetProfile {
            normal: Hermite {
                p0: 0.1,
                p1: 0.12,
                m0: 0.0,
                m1: 0.0,
            },
            shift: Hermite::ZERO,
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
            normal: Hermite {
                p0: 0.1,
                p1: 0.3,
                m0: 0.0,
                m1: 0.0,
            },
            shift: Hermite::ZERO,
        };
        let path = fitted(PathSeg::Line(line), &profile);
        let seg = path.segments().next().unwrap();
        for i in 0..=10 {
            let t = f64::from(i) / 10.0;
            let p = seg.eval(t);
            assert!((p.y - profile.normal.eval(t)).abs() < 1e-12);
            assert!((p.x - t).abs() < 1e-12);
        }
    }
}
