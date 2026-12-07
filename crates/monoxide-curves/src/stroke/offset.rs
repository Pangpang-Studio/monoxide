//! Offsetting a single bezier segment by a distance that may vary along it.
//!
//! Constant offsets are delegated to [`kurbo::offset::offset_cubic`]. Varying
//! offsets are approximated with [`kurbo::fit_to_bezpath`], using the offset
//! curve as a [`ParamCurveFit`] source.

use std::{array, iter, ops::Range};

use itertools::Itertools;
use kurbo::{
    BezPath, CubicBez, CurveFitSample, Line, ParamCurve, ParamCurveDeriv, ParamCurveFit, PathEl,
    PathSeg, Point, QuadBez, Vec2, common::solve_quadratic, fit_to_bezpath,
    offset::offset_cubic as draw_cubic_const,
};

use super::roots::{MERGE_REL, Root, find_roots, merge_roots};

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
    pub const ZERO: Self = Self::const_(0.);

    fn is_zero(&self) -> bool {
        *self == Self::ZERO
    }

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
    pub const fn const_(normal: f64) -> Self {
        Self {
            normal: Hermite::const_(normal),
            shift: Hermite::ZERO,
        }
    }

    pub fn is_const(&self) -> bool {
        self.shift.is_zero() && self.normal.is_const()
    }

    /// The first point of the offset curve of `seg`.
    pub fn applied_seg_start(&self, seg: &PathSeg) -> Point {
        let (t0, _) = seg.tangents();
        let (n, s) = (self.normal.p0, self.shift.p0);
        seg.start() + n * t0.turn_90() + s * t0
    }

    /// The last point of the offset curve of `seg`.
    pub fn applied_seg_end(&self, seg: &PathSeg) -> Point {
        let (_, t1) = seg.tangents();
        let (n, s) = (self.normal.p1, self.shift.p1);
        seg.end() + n * t1.turn_90() + s * t1
    }

    /// Appends the offset of `seg` to `out`, whose current point must be the
    /// start of the offset curve, i.e. [`Self::applied_seg_start`] of `seg`.
    pub fn draw(&self, seg: PathSeg, tolerance: f64, out: &mut BezPath) {
        match seg {
            PathSeg::Line(line) => self.draw_line(line, out),
            PathSeg::Cubic(c) if is_degenerate(&c) => {
                self.draw_line(Line::new(c.p0, c.p3), out);
            }
            PathSeg::Cubic(c) => self.draw_cubic(c, tolerance, out),
            PathSeg::Quad(q) => self.draw(PathSeg::Cubic(q.raise()), tolerance, out),
        }
    }

    /// A line offset by a profile is an exact cubic: every term is a cubic
    /// polynomial.
    fn draw_line(&self, line: Line, out: &mut BezPath) {
        let chord = line.p1 - line.p0;
        let t = chord.normalize();
        let n = t.turn_90();

        let (dn, ds) = (self.normal.bezier(), self.shift.bezier());
        let [_c0, c1, c2, c3] =
            array::from_fn(|i| line.p0 + chord * (i as f64 / 3.) + dn[i] * n + ds[i] * t);

        if self.is_const() {
            out.line_to(c3);
        } else {
            out.curve_to(c1, c2, c3);
        }
    }

    fn draw_cubic(&self, c: CubicBez, tolerance: f64, out: &mut BezPath) {
        if self.is_const() {
            let mut path = BezPath::new();
            draw_cubic_const(c, self.normal.p0, tolerance, &mut path);

            let mut els = path.into_elements();
            els.retain(|el| !matches!(el, PathEl::MoveTo(_)));
            out.extend(els);
            return;
        }

        // Where the derivative of the source vanishes, its tangent generally
        // flips, and the offset curve jumps from one side to the other. The
        // fitting only works on continuous pieces, so every piece is fitted on
        // its own and the jumps are bridged by lines.
        let cuts = stationary_params(&c);
        let bounds = iter::once(0.).chain(cuts).chain(iter::once(1.));
        for (a, b) in bounds.tuple_windows() {
            let piece = Self {
                normal: self.normal.restrict(a, b),
                shift: self.shift.restrict(a, b),
            };
            let src = VaryingOffset::new(c.subsegment(a..b), piece);

            let start = src.sample_pt_tangent(0., 1.).p;
            let far = |p: Point| p.distance(start) > tolerance * 1e-3;
            if a > 0. && out.current_position().is_none_or(far) {
                out.line_to(start);
            }

            let mut els = fit_to_bezpath(&src, tolerance).into_elements();
            els.retain(|el| !matches!(el, PathEl::MoveTo(_)));
            out.extend(els);
        }
    }
}

/// The tolerance to use for the cubic fitting of offset curves.
pub const OFFSET_TOLERANCE: f64 = 1e-4;

/// Quantities below this, relative to the magnitude of the terms they are
/// computed from, are considered to be zero.
const REL_EPS: f64 = 1e-9;

/// A tangential reversal of the offset curve whose speed is below this
/// fraction of the typical speed is a sharp turn.
const SHARP_TURN_REL: f64 = 0.1;

/// A singularity this close to either end of a range, relative to its width, is
/// not reported to the fitting; the end is treated as the singularity instead.
const BREAK_MARGIN_REL: f64 = 1e-4;

/// Parametric distances to look at, from a point where the derivative
/// vanishes, for the direction in which the curve leaves it.
const LIMIT_STEPS: [f64; 4] = [1e-6, 1e-4, 1e-2, 1e-1];

/// A line shorter than this is a point.
const DEGENERATE_EPS: f64 = 1e-12;

/// The size of a cubic, as the farthest control point from the start.
fn cubic_scale(c: &CubicBez) -> f64 {
    [c.p1, c.p2, c.p3]
        .into_iter()
        .map(|p| (p - c.p0).hypot())
        .fold(0., f64::max)
}

/// The parameters in `(0, 1)` where the derivative of `c` vanishes.
fn stationary_params(c: &CubicBez) -> Vec<f64> {
    let d = c.deriv();
    let floor = REL_EPS * cubic_scale(c);

    // The derivative `a0 + a1 t + a2 t²`.
    let a0 = d.p0.to_vec2();
    let a1 = (d.p1 - d.p0) * 2.;
    let a2 = d.p0.to_vec2() - d.p1.to_vec2() * 2. + d.p2.to_vec2();

    // A stationary point is a root of both components, so solve for the one
    // that is better conditioned.
    let (c0, c1, c2) =
        if a0.x.abs() + a1.x.abs() + a2.x.abs() >= a0.y.abs() + a1.y.abs() + a2.y.abs() {
            (a0.x, a1.x, a2.x)
        } else {
            (a0.y, a1.y, a2.y)
        };
    solve_quadratic(c0, c1, c2)
        .into_iter()
        .filter(|&t| 0. < t && t < 1. && d.eval(t).to_vec2().hypot() <= floor)
        .collect()
}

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
                let floor = REL_EPS * cubic_scale(c);
                let gate = |v: Vec2| (v.hypot() > floor).then_some(v);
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
///
/// The derivative of the source may only vanish at its ends; see
/// [`stationary_params`].
struct VaryingOffset {
    c: CubicBez,
    /// The derivative of `c`.
    d: QuadBez,
    profile: OffsetProfile,
    /// Derivatives of `c` that are shorter than this are zero.
    speed_floor: f64,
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

impl Frame {
    /// The vector with the given components in this frame.
    fn vec(&self, v: Velocity) -> Vec2 {
        v.t * self.t + v.n * self.t.turn_90()
    }
}

/// The derivative of the offset curve, in the `(T, N)` frame of the source.
#[derive(Debug, Clone, Copy)]
struct Velocity {
    /// The component along the source tangent `T`.
    t: f64,
    /// The component along the left normal `N`.
    n: f64,
    /// The sum of the magnitudes of the terms that both components are made of.
    /// Whatever is much smaller than this is the result of cancellation.
    scale: f64,
}

/// A place where the offset curve stops, or turns around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Singularity {
    /// The speed is zero, and the direction of travel flips discontinuously.
    /// The derivative says nothing about where the curve is heading.
    Cusp,
    /// The speed gets very low without vanishing. The direction of travel turns
    /// around quickly but continuously, and the derivative is still the
    /// tangent.
    SharpTurn,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Break {
    t: f64,
    kind: Singularity,
}

impl Velocity {
    /// Both components, relative to [`Self::scale`].
    fn unit(self) -> (f64, f64) {
        match self.scale {
            s if s > 0. => (self.t / s, self.n / s),
            _ => (0., 0.),
        }
    }

    fn classify(self) -> Option<Singularity> {
        let (t, n) = self.unit();
        match t.hypot(n) {
            speed if speed <= REL_EPS => Some(Singularity::Cusp),
            speed if speed <= SHARP_TURN_REL => Some(Singularity::SharpTurn),
            _ => None,
        }
    }
}

/// The side from which a parameter is approached when it is not specified: only
/// the very end of the range can't be approached from above.
fn side_of(t: f64) -> f64 {
    if t >= 1. { -1. } else { 1. }
}

impl VaryingOffset {
    fn new(c: CubicBez, profile: OffsetProfile) -> Self {
        Self {
            c,
            d: c.deriv(),
            profile,
            speed_floor: REL_EPS * cubic_scale(&c),
        }
    }

    /// The frame at `t`. Where the derivative of the source vanishes, the
    /// tangent has different limits on each side, and `side` picks one.
    fn frame(&self, t: f64, side: f64) -> Frame {
        let deriv = self.d.eval(t).to_vec2();
        if deriv.hypot() > self.speed_floor {
            return self.regular_frame(t, deriv);
        }

        let dir = side.signum();
        let limit = LIMIT_STEPS.iter().find_map(|h| {
            let t1 = (t + dir * h).clamp(0., 1.);
            let d1 = self.d.eval(t1).to_vec2();
            (d1.hypot() > self.speed_floor).then(|| self.regular_frame(t1, d1))
        });

        // The tangents at the ends must agree with `SegExt::tangents`, as the
        // outline is built around them.
        let (t_in, t_out) = PathSeg::Cubic(self.c).tangents();
        let tan = match &limit {
            _ if t == 0. && dir > 0. => t_in,
            _ if t == 1. && dir < 0. => t_out,
            Some(f) => f.t,
            None if dir > 0. => t_in,
            None => t_out,
        };
        Frame {
            deriv,
            t: tan,
            turn: limit.map_or(0., |f| f.turn),
        }
    }

    /// The frame at `t`, where the derivative `deriv` of the source is not zero.
    fn regular_frame(&self, t: f64, deriv: Vec2) -> Frame {
        let speed2 = deriv.hypot2();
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

    /// The derivative of the offset curve.
    fn velocity(&self, t: f64, f: &Frame) -> Velocity {
        let (n, s) = (self.profile.normal.eval(t), self.profile.shift.eval(t));
        let (dn, ds) = (self.profile.normal.deriv(t), self.profile.shift.deriv(t));
        let speed = f.deriv.hypot();
        Velocity {
            t: speed - f.turn * n + ds,
            n: dn + f.turn * s,
            scale: speed + (f.turn * n).abs() + ds.abs() + dn.abs() + (f.turn * s).abs(),
        }
    }

    /// The singularities of the offset curve within `range`, in order.
    ///
    /// The offset curve can only stop or turn around where its derivative is
    /// small, in which case at least one of the two components of the
    /// derivative is a root, either by changing sign or by touching zero. So
    /// find the roots of both, and classify them by the whole derivative.
    fn singularities(&self, range: &Range<f64>) -> Vec<Break> {
        let velocity_at = |t: f64| self.velocity(t, &self.frame(t, side_of(t)));

        let components: [fn(Velocity) -> f64; 2] = [|v| v.unit().0, |v| v.unit().1];
        let mut roots: Vec<Root> = components
            .into_iter()
            .flat_map(|comp| find_roots(|t| comp(velocity_at(t)), range.clone(), REL_EPS))
            .collect();
        merge_roots(&mut roots, (range.end - range.start) * MERGE_REL);

        roots
            .into_iter()
            .filter_map(|root| {
                let kind = velocity_at(root.t).classify()?;
                Some(Break { t: root.t, kind })
            })
            .collect()
    }

    /// The direction in which the offset curve leaves (`side > 0`) or arrives
    /// at (`side < 0`) the point at `t`.
    fn tangent(&self, t: f64, side: f64, f: &Frame) -> Vec2 {
        let v = self.velocity(t, f);
        if v.classify() != Some(Singularity::Cusp) {
            return f.vec(v);
        }

        // At a cusp, the derivative is zero and the tangent is only defined on
        // each side. Take the actual derivative a little inside, and if that
        // is still zero, the secant to there.
        let dir = side.signum();
        let mut last = t;
        for h in LIMIT_STEPS {
            last = (t + dir * h).clamp(0., 1.);
            if last == t {
                break;
            }

            let f1 = self.frame(last, side);
            let v1 = self.velocity(last, &f1);
            if v1.classify() != Some(Singularity::Cusp) {
                return f1.vec(v1);
            }
        }
        (self.point(last, &self.frame(last, side)) - self.point(t, f)) * dir
    }
}

impl ParamCurveFit for VaryingOffset {
    fn sample_pt_tangent(&self, t: f64, sign: f64) -> CurveFitSample {
        let f = self.frame(t, sign);
        CurveFitSample {
            p: self.point(t, &f),
            tangent: self.tangent(t, sign, &f),
        }
    }

    fn sample_pt_deriv(&self, t: f64) -> (Point, Vec2) {
        let f = self.frame(t, side_of(t));
        (self.point(t, &f), f.vec(self.velocity(t, &f)))
    }

    fn break_cusp(&self, range: Range<f64>) -> Option<f64> {
        // Not reporting the ends, where the fitting is already told which side
        // it is on, avoids subdividing forever.
        let margin = (range.end - range.start) * BREAK_MARGIN_REL;
        self.singularities(&range)
            .into_iter()
            .map(|b| b.t)
            .find(|&t| range.start + margin < t && t < range.end - margin)
    }
}

fn is_degenerate(c: &CubicBez) -> bool {
    // All control points collinear *and* no turning back: kurbo's offset does
    // not handle these, but they are equivalent to a line.
    let chord = c.p3 - c.p0;
    let len = chord.hypot();
    if len <= REL_EPS * cubic_scale(c) {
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

    use super::{OFFSET_TOLERANCE as TOL, *};

    fn s_curve() -> CubicBez {
        CubicBez::new((0.0, 0.0), (0.6, 0.6), (0.4, -0.5), (1.0, 0.1))
    }

    fn fitted(seg: PathSeg, profile: &OffsetProfile) -> BezPath {
        let mut path = BezPath::new();
        path.move_to(profile.applied_seg_start(&seg));
        profile.draw(seg, TOL, &mut path);
        path
    }

    /// The farthest any point of the ideal offset curve is from the fitted
    /// path.
    fn max_deviation(c: CubicBez, profile: &OffsetProfile, path: &BezPath) -> f64 {
        let src = VaryingOffset::new(c, *profile);
        (0..=200)
            .map(|i| {
                let t = f64::from(i) / 200.0;
                let target = src.point(t, &src.frame(t, side_of(t)));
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
        let profile = OffsetProfile::const_(0.05);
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
            shift: Hermite::const_(0.03),
        };
        let path = fitted(PathSeg::Cubic(c), &profile);
        assert!(max_deviation(c, &profile, &path) < 2.0 * TOL);
        let end = profile.applied_seg_end(&PathSeg::Cubic(c));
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

    /// A tight bend whose radius of curvature is smaller than the offset.
    fn tight_bend() -> CubicBez {
        CubicBez::new((0.0, 0.0), (0.3, 0.0), (0.3, 0.1), (0.0, 0.1))
    }

    fn offset_normal(p0: f64, p1: f64) -> OffsetProfile {
        OffsetProfile {
            normal: Hermite {
                p0,
                p1,
                m0: 0.0,
                m1: 0.0,
            },
            shift: Hermite::ZERO,
        }
    }

    #[test]
    fn constant_offset_has_cusps_with_one_sided_tangents() {
        let src = VaryingOffset::new(tight_bend(), OffsetProfile::const_(0.1));
        let found = src.singularities(&(0.0..1.0));
        assert!(!found.is_empty());
        for b in found {
            assert_eq!(b.kind, Singularity::Cusp, "{b:?}");

            let leaving = src.sample_pt_tangent(b.t, 1.0).tangent;
            let arriving = src.sample_pt_tangent(b.t, -1.0).tangent;
            assert!(leaving.hypot() > 0. && arriving.hypot() > 0.);
            assert!(leaving.normalize().dot(arriving.normalize()) < -0.99);
        }
    }

    #[test]
    fn varying_offset_turns_sharply_with_actual_derivative() {
        let src = VaryingOffset::new(tight_bend(), offset_normal(0.1, 0.12));
        let found = src.singularities(&(0.0..1.0));
        assert!(!found.is_empty());
        for b in found {
            assert_eq!(b.kind, Singularity::SharpTurn, "{b:?}");

            let leaving = src.sample_pt_tangent(b.t, 1.0).tangent;
            let arriving = src.sample_pt_tangent(b.t, -1.0).tangent;
            let (point, deriv) = src.sample_pt_deriv(b.t);
            assert!(deriv.hypot() > 0.);
            assert_eq!(leaving, deriv);
            assert_eq!(arriving, deriv);
            assert_eq!(point, src.sample_pt_tangent(b.t, 1.0).p);
        }
    }

    #[test]
    fn stationary_offset_without_sign_change_is_a_cusp() {
        // A straight source with unit speed, and a shift that drives the
        // offset curve backward exactly enough to touch a standstill at
        // `t = 0.3` and move forward again.
        let (k, t0) = (10.0, 0.3);
        let shift = |t: f64| -t + k * (t - t0).powi(3) / 3.0;
        let dshift = |t: f64| -1.0 + k * (t - t0).powi(2);
        let profile = OffsetProfile {
            normal: Hermite::ZERO,
            shift: Hermite {
                p0: shift(0.0),
                p1: shift(1.0),
                m0: dshift(0.0),
                m1: dshift(1.0),
            },
        };
        let line = CubicBez::new((0.0, 0.0), (1. / 3., 0.0), (2. / 3., 0.0), (1.0, 0.0));
        let src = VaryingOffset::new(line, profile);

        let [found] = src.singularities(&(0.0..1.0))[..] else {
            panic!("expected a single singularity");
        };
        assert_eq!(found.kind, Singularity::Cusp);
        assert!((found.t - t0).abs() < 1e-4, "{found:?}");
        assert!(src.break_cusp(0.0..1.0).is_some());
        // The range is bounded by the singularity, so it is not reported again.
        assert!(src.break_cusp(found.t..1.0).is_none());
        assert!(src.break_cusp(0.0..found.t).is_none());
    }

    #[test]
    fn cusp_of_source_is_detected_and_bridged() {
        // The derivative vanishes at `t = 0.5`, where the tangent flips.
        let c = CubicBez::new((0.0, 0.0), (1.0, 1.0), (-0.5, 1.0), (1.5, 0.0));
        let [t0] = stationary_params(&c)[..] else {
            panic!("expected a single stationary point");
        };
        assert!((t0 - 0.5).abs() < 1e-9);

        let profile = offset_normal(0.05, 0.06);
        let path = fitted(PathSeg::Cubic(c), &profile);
        assert!(path.is_finite());
        let end = profile.applied_seg_end(&PathSeg::Cubic(c));
        assert!((path.segments().last().unwrap().end() - end).hypot() < 1e-9);

        // The two sides of the cusp are `2 * 0.055` apart.
        let jump = path.segments().find_map(|s| match s {
            PathSeg::Line(l) => Some((l.p1 - l.p0).hypot()),
            _ => None,
        });
        assert!((jump.unwrap() - 0.11).abs() < 1e-3, "{jump:?}");
    }

    #[test]
    fn stationary_end_of_source_uses_the_limit_tangent() {
        // The derivative vanishes at the start: the tangent there is toward
        // the second control point.
        let c = CubicBez::new((0.0, 0.0), (0.0, 0.0), (1.0, 1.0), (2.0, 0.0));
        assert!(stationary_params(&c).is_empty());

        let profile = OffsetProfile {
            normal: Hermite {
                p0: 0.05,
                p1: -0.04,
                m0: 0.0,
                m1: 0.1,
            },
            shift: Hermite::const_(0.03),
        };
        let path = fitted(PathSeg::Cubic(c), &profile);
        assert!(path.is_finite());
        assert!(max_deviation(c, &profile, &path) < 2.0 * TOL);
    }
}
