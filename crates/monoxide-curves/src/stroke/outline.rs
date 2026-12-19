//! Stroking spiro curves into cubic outlines.
//!
//! The spiro curve is first converted into cubic beziers. Each side of the
//! stroke is then the offset of these beziers (see [`super::offset`]), with an
//! offset profile interpolated from the per-knot stroke attributes, and the
//! offset segments joined at corners (see [`super::join`]).

use itertools::Itertools;
use kurbo::{BezPath, ParamCurve, ParamCurveArclen, PathEl, PathSeg, Vec2};
use monoxide_spiro::SpiroCpTy;

use super::{
    ensure_single_piece,
    join::{Corner, is_corner},
    offset::{Hermite, OffsetProfile, SegExt},
    widths::solve_stroke_attrs,
};
use crate::{
    CubicBezier, SpiroCurve, convert,
    debug::{CurveDebugger, DebugPointKind},
    error::{Error, Result},
};

impl SpiroCurve {
    /// Strokes a spiro curve, returning the outline as closed cubic contours.
    ///
    /// A closed input gives two contours, one for each side of the stroke,
    /// where the right side is reversed so that the area in between has a
    /// non-zero winding number. An open input gives a single contour with butt
    /// caps.
    ///
    /// The outline might overlap itself at tight bends and inner corners, so it
    /// should be filled with the non-zero rule.
    pub fn stroke_to_cubic(
        &self,
        width: f64,
        dbg: &mut impl CurveDebugger,
    ) -> Result<Vec<CubicBezier>> {
        // This ensures that the `curve` has >= 2 points.
        ensure_single_piece(&self.points)?;
        let is_closed = self.points[0].ty != SpiroCpTy::Open;

        let (curves, indices) = convert::spiro_to_cube_with_indices(&self.points)?;
        let [cubic] = &curves[..] else {
            return Err(Error::internal(
                "`spiro_to_cube_with_indices()` should return a single contour for one spiro piece",
            ));
        };
        if indices.iter().any(|idx| idx.curve_index != 0) {
            return Err(Error::internal(
                "spiro knot markers unexpectedly referenced multiple cubic contours",
            ));
        }

        // Each knot's index is the index of the segment starting at that knot.
        let mut bounds = indices.into_iter().map(|x| x.segment_index).collect_vec();
        if !is_closed {
            // Open curves don't have the last knot logged.
            bounds.push(cubic.segment_count());
        }
        let knot_count = self.knot_count();
        let span_count = knot_count - usize::from(!is_closed);
        // The segments of the last span end at the end of the curve.
        let mut span_bounds = bounds.clone();
        if is_closed {
            span_bounds.push(cubic.segment_count());
        }
        if bounds.len() != knot_count || span_bounds.len() != span_count + 1 {
            return Err(Error::internal(
                "spiro knot indices do not match the control points",
            ));
        }

        let attrs = solve_stroke_attrs(self, is_closed, cubic, &bounds)?;

        let accuracy = 1e-4;
        let segs = cubic.segment_iter().map(PathSeg::from).collect_vec();
        let seg_lens = segs.iter().map(|s| s.arclen(accuracy)).collect_vec();
        debug_assert!(
            seg_lens.iter().all(|&l| l > 0.),
            "segment lengths must be strictly positive",
        );
        let span_lens = span_bounds
            .iter()
            .tuple_windows()
            .map(|(&w0, &w1)| seg_lens[w0..w1].iter().sum())
            .collect_vec();

        // The offsets at each knot, as `(normal, shift)` for the left and the
        // right side respectively.
        let mut left_knots = Vec::with_capacity(knot_count);
        let mut right_knots = Vec::with_capacity(knot_count);
        for (idx, cp) in self.knots().enumerate() {
            let shear = knot_shear(self, &segs, &bounds, idx, is_closed);
            let w = width * attrs.width_factors[idx];
            let aln = attrs.alignments[idx];

            let left = w * aln;
            left_knots.push((left, left * shear));
            let right = w * (1. - aln);
            right_knots.push((-right, -right * shear));

            let (t_in, t_out) = knot_tangents(&segs, bounds[idx], is_closed);
            let t = t_in.or(t_out).unwrap_or((1., 0.).into());
            let at = (cp.x, cp.y).into();
            dbg.point(DebugPointKind::Curve, at, format_args!("spiro({idx})"));
            for (d, e) in [left_knots[idx], right_knots[idx]] {
                dbg.line(at, at + d * t.turn_90() + e * t, format_args!(""));
            }
        }

        let build_side =
            |knots: &[_]| build_side(&segs, &span_bounds, &span_lens, &seg_lens, knots, is_closed);

        let mut left = build_side(&left_knots);
        let right = build_side(&right_knots).reverse_subpaths();

        if is_closed {
            return Ok([&left, &right].map(CubicBezier::from_kurbo).to_vec());
        }

        // Connect the end of `left` to the start of `right` with a butt cap,
        // and close the result.
        for el in right.into_elements() {
            match el {
                PathEl::MoveTo(p) => left.line_to(p),
                el => left.push(el),
            }
        }
        left.close_path();
        Ok(vec![CubicBezier::from_kurbo(&left)])
    }
}

/// The shear of the offset at a knot caused by a tangent override.
///
/// This value is defined as `tan(θ)` where `θ` is the angle between the tangent
/// and the normal, i.e. the offset is moved along the tangent by this ratio of
/// its normal distance, so that the stroke keeps its width perpendicular to the
/// actual curve while its edge leaves the knot along the overridden normal.
fn knot_shear(
    curve: &SpiroCurve,
    segs: &[PathSeg],
    bounds: &[usize],
    knot: usize,
    is_closed: bool,
) -> f64 {
    let Some(over) = curve.tangents.get(&knot) else {
        return 0.;
    };
    let tan = match knot_tangents(segs, bounds[knot], is_closed) {
        (Some(i), Some(o)) if is_corner(i, o) => return 0.,
        (None, None) => return 0.,
        (Some(t), _) | (_, Some(t)) => t,
    };

    let over = over.to_vec2();
    if over.hypot2() == 0. {
        return 0.;
    }

    // Shears larger than this (as tan(θ)) are clamped, so that tangent
    // overrides almost perpendicular to the curve do not explode.
    let max_shear = 50.;
    (over.cross(tan) / over.dot(tan)).clamp(-max_shear, max_shear)
}

/// The unit tangents entering and leaving a knot, if any.
fn knot_tangents(
    segs: &[PathSeg],
    start_idx: usize,
    is_closed: bool,
) -> (Option<Vec2>, Option<Vec2>) {
    (
        match start_idx {
            1.. => Some(segs[start_idx - 1].tangents().1),
            0 if is_closed => segs.last().map(|s| s.tangents().1),
            0 => None,
        },
        (start_idx < segs.len()).then(|| segs[start_idx].tangents().0),
    )
}

/// Builds one side of the stroke.
///
/// `knots` has the `(normal, shift)` offset at each knot.
fn build_side(
    segs: &[PathSeg],
    span_bounds: &[usize],
    span_lens: &[f64],
    seg_lens: &[f64],
    knots: &[(f64, f64)],
    is_closed: bool,
) -> BezPath {
    if segs.is_empty() {
        return BezPath::new();
    }

    let (normals, shifts): (Vec<_>, Vec<_>) = knots.iter().copied().unzip();
    let slopes_normal = knot_slopes(&normals, span_lens, is_closed);
    let slopes_shift = knot_slopes(&shifts, span_lens, is_closed);

    let mut profiles = vec![OffsetProfile::const_(0.); segs.len()];
    for (span, (&lo, &hi)) in span_bounds.iter().tuple_windows().enumerate() {
        let next = (span + 1) % knots.len();
        let len = span_lens[span];
        let hermite = |values: &[_], slopes: &[_]| Hermite {
            p0: values[span],
            m0: slopes[span] * len,
            p1: values[next],
            m1: slopes[next] * len,
        };
        let normal = hermite(&normals, &slopes_normal);
        let shift = hermite(&shifts, &slopes_shift);

        let mut done = 0.;
        for seg in lo..hi {
            debug_assert!(
                len > 0.,
                "illegal span {span} with length {len}; expected positive value",
            );
            let (u0, u1) = (done / len, (done + seg_lens[seg]) / len);
            done += seg_lens[seg];
            profiles[seg] = OffsetProfile {
                normal: normal.restrict(u0, u1.max(u0)),
                shift: shift.restrict(u0, u1.max(u0)),
            };
        }
    }

    let mut path = BezPath::new();

    path.move_to(profiles[0].applied_seg_start(&segs[0]));
    for (curr, seg_curr) in segs.iter().enumerate() {
        profiles[curr].draw(segs[curr], &mut path);
        let next = match (curr + 1) % segs.len() {
            0 if is_closed => 0,
            0 => break,
            next => next,
        };

        let tip_in = profiles[curr].applied_seg_end(seg_curr);
        let seg_next = &segs[next];
        let tip_out = profiles[next].applied_seg_start(seg_next);

        if is_corner(seg_curr.tangents().1, seg_next.tangents().0) {
            Corner {
                tip_in,
                tip_out,
                tan_in: seg_curr.tangents().1,
                tan_out: seg_next.tangents().0,
                pivot: seg_curr.end(),
                distance: profiles[curr].normal.p1,
            }
            .draw(&mut path);
            continue;
        }

        path.line_to(tip_out);
    }

    if is_closed {
        path.close_path();
    }
    path
}

/// The slope (per unit of arclength) of a monotone cubic interpolant through
/// the knot values, at each knot. Extrema get a flat slope, so that the
/// interpolation does not overshoot or wobble.
fn knot_slopes(values: &[f64], span_lens: &[f64], is_closed: bool) -> Vec<f64> {
    let n = values.len();
    let secant = |span| (values[(span + 1) % n] - values[span]) / span_lens[span];

    (0..n)
        .map(|i| {
            let prev = match i {
                1.. => Some(i - 1),
                0 if is_closed => Some(n - 1),
                0 => None,
            };
            let next = (i < span_lens.len()).then_some(i);
            let (prev, next) = match (prev, next) {
                (Some(prev), Some(next)) => (prev, next),
                (Some(s), None) | (None, Some(s)) => return secant(s),
                (None, None) => return 0.,
            };

            let (d0, d1) = (secant(prev), secant(next));
            if d0 * d1 <= 0. {
                return 0.;
            }

            let (h0, h1) = (span_lens[prev], span_lens[next]);
            let (w0, w1) = (h1 * 2. + h0, h1 + h0 * 2.);
            (w0 + w1) / (w0 / d0 + w1 / d1)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use kurbo::ParamCurveNearest;
    use monoxide_spiro::SpiroCp;

    use super::*;
    use crate::point::Point2D;

    fn cp(x: f64, y: f64, ty: SpiroCpTy) -> SpiroCp {
        SpiroCp { x, y, ty }
    }

    fn centerline(curve: &SpiroCurve) -> Vec<PathSeg> {
        crate::convert::spiro_to_cube(&curve.points)
            .unwrap()
            .iter()
            .flat_map(|c| c.to_kurbo().segments().collect::<Vec<_>>())
            .collect()
    }

    fn dist_to(segs: &[PathSeg], p: Point2D) -> f64 {
        segs.iter()
            .map(|s| s.nearest(p, 1e-9).distance_sq)
            .fold(f64::INFINITY, f64::min)
            .sqrt()
    }

    /// Samples points of the outline, excluding caps and corner joins.
    fn outline_samples(outline: &[CubicBezier]) -> Vec<Point2D> {
        outline
            .iter()
            .flat_map(|c| c.to_kurbo().segments().collect::<Vec<_>>())
            .filter(|s| matches!(s, PathSeg::Cubic(_)))
            .flat_map(|s| (0..=8).map(move |i| s.eval(f64::from(i) / 8.0)))
            .collect()
    }

    fn ring() -> SpiroCurve {
        let (r, n) = (0.5, 8);
        let pts = (0..n)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / f64::from(n);
                cp(r * a.cos(), r * a.sin(), SpiroCpTy::G4)
            })
            .collect();
        SpiroCurve::from_points(pts, true)
    }

    fn s_curve() -> SpiroCurve {
        SpiroCurve::from_points(
            vec![
                cp(0.0, 0.0, SpiroCpTy::Open),
                cp(0.75, 0.5, SpiroCpTy::G4),
                cp(1.5, 0.0, SpiroCpTy::G4),
                cp(2.25, -0.5, SpiroCpTy::G4),
                cp(3.0, 0.0, SpiroCpTy::EndOpen),
            ],
            false,
        )
    }

    #[test]
    fn closed_stroke_is_two_contours_at_half_width() {
        let curve = ring();
        let out = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|c| c.closed));
        let center = centerline(&curve);
        for p in outline_samples(&out) {
            let d = dist_to(&center, p);
            assert!((d - 0.05).abs() < 5e-4, "{d}");
        }
    }

    #[test]
    fn open_stroke_is_one_contour_at_half_width() {
        let curve = s_curve();
        let out = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        assert_eq!(out.len(), 1);
        assert!(out[0].closed);
        let center = centerline(&curve);
        let samples = outline_samples(&out);
        assert!(!samples.is_empty());
        for p in samples {
            let d = dist_to(&center, p);
            assert!((d - 0.05).abs() < 5e-4, "{d}");
        }
    }

    #[test]
    fn alignment_moves_the_stroke_to_one_side() {
        let mut curve = s_curve();
        for i in 0..curve.len() {
            curve.alignment.insert(i, 1.0);
        }
        let out = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        let center = centerline(&curve);
        let dists: Vec<f64> = outline_samples(&out)
            .into_iter()
            .map(|p| dist_to(&center, p))
            .collect();
        // One side is on the curve itself, the other a full width away.
        assert!(dists.iter().any(|d| *d < 5e-4));
        assert!(dists.iter().any(|d| (d - 0.1).abs() < 5e-4));
        assert!(dists.iter().all(|d| *d < 0.1 + 5e-4));
    }

    #[test]
    fn width_factors_taper_the_stroke() {
        let mut curve = s_curve();
        curve.width_factors.insert(0, 1.0);
        curve.width_factors.insert(4, 3.0);
        let out = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        let center = centerline(&curve);
        let max = outline_samples(&out)
            .into_iter()
            .map(|p| dist_to(&center, p))
            .fold(0.0, f64::max);
        assert!((max - 0.15).abs() < 2e-3, "{max}");
    }

    #[test]
    fn corners_are_mitered() {
        let curve = SpiroCurve::from_points(
            vec![
                cp(0.0, 0.0, SpiroCpTy::Open),
                cp(1.0, 0.0, SpiroCpTy::Corner),
                cp(1.0, 1.0, SpiroCpTy::EndOpen),
            ],
            false,
        );
        let out = curve.stroke_to_cubic(0.2, &mut ()).unwrap();
        let bb = kurbo::Shape::bounding_box(&out[0].to_kurbo());
        // The outer miter point is at (1.1, -0.1).
        assert!((bb.x1 - 1.1).abs() < 1e-9, "{bb:?}");
        assert!((bb.y0 + 0.1).abs() < 1e-9, "{bb:?}");
    }

    #[test]
    fn tangent_override_shears_the_stroke() {
        let plain = s_curve().stroke_to_cubic(0.1, &mut ()).unwrap();
        let mut curve = s_curve();
        // The curve is leaving the start at some direction; override it to
        // the x axis.
        curve.tangents.insert(0, Point2D::new(1.0, 0.0));
        let sheared = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        assert_ne!(plain[0].start, sheared[0].start);
        // The start moves along the tangent only, so the width perpendicular to
        // the curve is retained.
        let tan = centerline(&curve)[0].tangents().0;
        let moved = sheared[0].start - plain[0].start;
        assert!(moved.hypot() > 1e-3);
        assert!(moved.cross(tan).abs() < 1e-9, "{moved:?}");
    }

    #[test]
    fn anchors_are_single_knots_with_attributes() {
        use SpiroCpTy::*;

        // An anchor + handle pair in the middle, and an anchor ending the curve.
        let mut curve = SpiroCurve::from_points(
            vec![
                cp(0.0, 0.0, Open),
                cp(1.0, 1.0, Anchor),
                cp(2.0, 1.0, Handle),
                cp(3.0, 0.0, G4),
                cp(4.0, 1.0, Anchor),
                cp(4.0, 2.0, EndOpen),
            ],
            false,
        );
        assert_eq!(curve.knot_count(), 4);
        curve.alignment.insert(1, 0.0);
        curve.alignment.insert(2, 1.0);

        let out = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        let bb = kurbo::Shape::bounding_box(&out[0].to_kurbo());
        // The curve ends at the anchor, so it does not reach the handle.
        assert!(bb.y1 < 2.0, "{bb:?}");
        // At the anchor, the stroke is perpendicular to the (horizontal) tangent.
        let near = |p: kurbo::Point, q: (f64, f64)| (p.x - q.0).hypot(p.y - q.1) < 1e-6;
        let on = |q| out[0].to_kurbo().segments().any(|s| near(s.eval(0.0), q));
        assert!(on((1.0, 1.0)) || on((1.0, 1.1)) || on((1.0, 0.9)));
    }
}
