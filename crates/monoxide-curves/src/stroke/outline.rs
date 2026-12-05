//! Stroking spiro curves into cubic outlines.
//!
//! The spiro curve is first converted into cubic beziers. Each side of the
//! stroke is then the offset of these beziers (see [`super::offset`]), with an
//! offset profile interpolated from the per-knot stroke attributes, and the
//! offset segments joined at corners (see [`super::join`]).

use kurbo::{BezPath, ParamCurve, ParamCurveArclen, PathEl, PathSeg, Vec2};
use monoxide_spiro::SpiroCpTy;

use super::{
    ensure_single_piece,
    join::{Corner, is_corner, join},
    offset::{
        Hermite, OFFSET_TOLERANCE, OffsetProfile, offset_end, offset_segment, offset_start,
        unit_tangents,
    },
    widths::solve_stroke_attrs,
};
use crate::{
    CubicBezier, SpiroCurve,
    debug::{CurveDebugger, DebugPointKind},
    error::{Error, Result},
    point::Point2D,
};

/// Shears larger than this (as a tangent) are clamped, so that tangent
/// overrides almost perpendicular to the curve do not explode.
const MAX_SHEAR: f64 = 50.0;

const ARCLEN_ACCURACY: f64 = 1e-4;

/// Strokes a spiro curve, returning the outline as closed cubic contours.
///
/// A closed input gives two contours, one for each side of the stroke, where
/// the right side is reversed so that the area in between has a non-zero
/// winding number. An open input gives a single contour with butt caps.
///
/// The outline might overlap itself at tight bends and inner corners, so it
/// should be filled with the non-zero rule.
pub fn stroke_spiro_to_cubic(
    curve: &SpiroCurve,
    width: f64,
    dbg: &mut impl CurveDebugger,
) -> Result<Vec<CubicBezier>> {
    // This ensures that the `curve` has >= 2 points.
    ensure_single_piece(&curve.points)?;
    let is_closed = curve.points[0].ty != SpiroCpTy::Open;

    let (curves, indices) = crate::convert::spiro_to_cube_with_indices(&curve.points)?;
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
    let mut bounds: Vec<usize> = indices.into_iter().map(|x| x.segment_index).collect();
    if !is_closed {
        // Open curves don't have the last knot logged.
        bounds.push(cubic.segment_count());
    }
    let knot_count = curve.points.len();
    let span_count = if is_closed {
        knot_count
    } else {
        knot_count - 1
    };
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

    let segs: Vec<PathSeg> = cubic.segment_iter().map(PathSeg::from).collect();
    let attrs = solve_stroke_attrs(curve, is_closed, cubic, &bounds)?;

    let seg_lens: Vec<f64> = segs.iter().map(|s| s.arclen(ARCLEN_ACCURACY)).collect();
    let span_lens: Vec<f64> = span_bounds
        .windows(2)
        .map(|w| seg_lens[w[0]..w[1]].iter().sum())
        .collect();

    // The offsets at each knot, as `(normal, shift)` for the left and the
    // right side respectively.
    let mut left_knots = Vec::with_capacity(knot_count);
    let mut right_knots = Vec::with_capacity(knot_count);
    for (idx, cp) in curve.points.iter().enumerate() {
        let shear = knot_shear(curve, &segs, &bounds, idx, is_closed);
        let w = width * attrs.width_factors[idx];
        let left = w * attrs.alignments[idx];
        let right = w * (1.0 - attrs.alignments[idx]);
        left_knots.push((left, left * shear));
        right_knots.push((-right, -right * shear));

        let (tin, tout) = knot_tangents(&segs, &bounds, idx, is_closed);
        let t = tin.or(tout).unwrap_or(Vec2::new(1.0, 0.0));
        let at = Point2D::new(cp.x, cp.y);
        dbg.point(DebugPointKind::Curve, at, format_args!("spiro({idx})"));
        for (d, e) in [left_knots[idx], right_knots[idx]] {
            dbg.line(at, at + d * t.turn_90() + e * t, format_args!(""));
        }
    }

    let left = build_side(
        &segs,
        &span_bounds,
        &span_lens,
        &seg_lens,
        &left_knots,
        is_closed,
    );
    let right = build_side(
        &segs,
        &span_bounds,
        &span_lens,
        &seg_lens,
        &right_knots,
        is_closed,
    );
    let right = right.reverse_subpaths();

    if is_closed {
        return Ok(vec![
            CubicBezier::from_kurbo(&left),
            CubicBezier::from_kurbo(&right),
        ]);
    }
    Ok(vec![CubicBezier::from_kurbo(&concat_with_caps(
        left, &right,
    ))])
}

/// Connects the end of `first` to the start of `second` with a butt cap, and
/// closes the result.
fn concat_with_caps(mut first: BezPath, second: &BezPath) -> BezPath {
    for el in second.elements() {
        match *el {
            PathEl::MoveTo(p) => first.line_to(p),
            el => first.push(el),
        }
    }
    first.close_path();
    first
}

/// The unit tangents entering and leaving a knot, if any.
fn knot_tangents(
    segs: &[PathSeg],
    bounds: &[usize],
    knot: usize,
    is_closed: bool,
) -> (Option<Vec2>, Option<Vec2>) {
    let start = bounds[knot];
    let out = (start < segs.len()).then(|| unit_tangents(segs[start]).0);
    let in_ = if start > 0 {
        Some(unit_tangents(segs[start - 1]).1)
    } else if is_closed {
        segs.last().map(|s| unit_tangents(*s).1)
    } else {
        None
    };
    (in_, out)
}

/// The shear of the offset at a knot caused by a tangent override: the offset
/// is moved along the tangent by this ratio of its normal distance, so that
/// the stroke keeps its width perpendicular to the actual curve while its edge
/// leaves the knot along the overridden normal.
fn knot_shear(
    curve: &SpiroCurve,
    segs: &[PathSeg],
    bounds: &[usize],
    knot: usize,
    is_closed: bool,
) -> f64 {
    let Some(over) = curve.tangents.get(&knot) else {
        return 0.0;
    };
    let (tin, tout) = knot_tangents(segs, bounds, knot, is_closed);
    let tan = match (tin, tout) {
        (Some(i), Some(o)) if is_corner(i, o) => return 0.0, // cannot override a corner
        (Some(t), _) | (_, Some(t)) => t,
        (None, None) => return 0.0,
    };
    let over = Vec2::new(over.x, over.y);
    if over.hypot2() == 0.0 {
        return 0.0;
    }
    // A heading is only a direction of the line, not of travel.
    let over = if over.dot(tan) < 0.0 { -over } else { over };
    let (along, across) = (over.dot(tan), tan.cross(over));
    (-across / along).clamp(-MAX_SHEAR, MAX_SHEAR)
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
    let profiles = segment_profiles(
        segs.len(),
        span_bounds,
        span_lens,
        seg_lens,
        knots,
        is_closed,
    );

    // Zero-length segments have no direction to offset along.
    let live: Vec<usize> = (0..segs.len())
        .filter(|&i| {
            let s = segs[i];
            seg_lens[i] > 1e-12 || (s.end() - s.start()).hypot() > 1e-12
        })
        .collect();

    let mut path = BezPath::new();
    let Some(&first) = live.first() else {
        return path;
    };
    path.move_to(offset_start(segs[first], &profiles[first]));
    for (n, &i) in live.iter().enumerate() {
        offset_segment(segs[i], &profiles[i], OFFSET_TOLERANCE, &mut path);
        let next = match live.get(n + 1) {
            Some(&j) => j,
            None if is_closed => first,
            None => break,
        };
        let (seg, nseg) = (segs[i], segs[next]);
        let (tan_in, tan_out) = (unit_tangents(seg).1, unit_tangents(nseg).0);
        let tip_in = offset_end(seg, &profiles[i]);
        let tip_out = offset_start(nseg, &profiles[next]);
        if is_corner(tan_in, tan_out) {
            join(
                &mut path,
                &Corner {
                    pivot: seg.end(),
                    tan_in,
                    tan_out,
                    tip_in,
                    tip_out,
                    distance: profiles[i].normal.p1,
                },
            );
        } else if (tip_out - tip_in).hypot2() > 1e-24 {
            path.line_to(tip_out);
        }
    }
    if is_closed {
        path.close_path();
    }
    path
}

/// The offset profile of each segment, interpolated between the knots.
fn segment_profiles(
    seg_count: usize,
    span_bounds: &[usize],
    span_lens: &[f64],
    seg_lens: &[f64],
    knots: &[(f64, f64)],
    is_closed: bool,
) -> Vec<OffsetProfile> {
    let normals: Vec<f64> = knots.iter().map(|k| k.0).collect();
    let shifts: Vec<f64> = knots.iter().map(|k| k.1).collect();
    let normal_slopes = knot_slopes(&normals, span_lens, is_closed);
    let shift_slopes = knot_slopes(&shifts, span_lens, is_closed);

    let mut profiles = vec![OffsetProfile::constant(0.0); seg_count];
    for (span, bounds) in span_bounds.windows(2).enumerate() {
        let next = (span + 1) % knots.len();
        let len = span_lens[span];
        let hermite = |values: &[f64], slopes: &[f64]| Hermite {
            p0: values[span],
            p1: values[next],
            m0: slopes[span] * len,
            m1: slopes[next] * len,
        };
        let normal = hermite(&normals, &normal_slopes);
        let shift = hermite(&shifts, &shift_slopes);

        let mut done = 0.0;
        for seg in bounds[0]..bounds[1] {
            let (u0, u1) = if len > 0.0 {
                (done / len, (done + seg_lens[seg]) / len)
            } else {
                (0.0, 1.0)
            };
            done += seg_lens[seg];
            profiles[seg] = OffsetProfile {
                normal: normal.restrict(u0, u1.max(u0)),
                shift: shift.restrict(u0, u1.max(u0)),
            };
        }
    }
    profiles
}

/// The slope (per unit of arclength) of a monotone cubic interpolant through
/// the knot values, at each knot. Extrema get a flat slope, so that the
/// interpolation does not overshoot or wobble.
fn knot_slopes(values: &[f64], span_lens: &[f64], is_closed: bool) -> Vec<f64> {
    let n = values.len();
    let secant = |span: usize| {
        if span_lens[span] > 0.0 {
            (values[(span + 1) % n] - values[span]) / span_lens[span]
        } else {
            0.0
        }
    };
    (0..n)
        .map(|i| {
            let prev = match i {
                0 if is_closed => Some(n - 1),
                0 => None,
                _ => Some(i - 1),
            };
            let next = (i < span_lens.len()).then_some(i);
            match (prev, next) {
                (Some(p), Some(q)) => {
                    let (d0, d1) = (secant(p), secant(q));
                    if d0 * d1 <= 0.0 {
                        0.0
                    } else {
                        let (h0, h1) = (span_lens[p], span_lens[q]);
                        let (w0, w1) = (h1 * 2.0 + h0, h1 + h0 * 2.0);
                        (w0 + w1) / (w0 / d0 + w1 / d1)
                    }
                }
                (Some(s), None) | (None, Some(s)) => secant(s),
                (None, None) => 0.0,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use kurbo::ParamCurveNearest;
    use monoxide_spiro::SpiroCp;

    use super::*;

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
        let out = stroke_spiro_to_cubic(&curve, 0.1, &mut ()).unwrap();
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
        let out = stroke_spiro_to_cubic(&curve, 0.1, &mut ()).unwrap();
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
        let out = stroke_spiro_to_cubic(&curve, 0.1, &mut ()).unwrap();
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
        let out = stroke_spiro_to_cubic(&curve, 0.1, &mut ()).unwrap();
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
        let out = stroke_spiro_to_cubic(&curve, 0.2, &mut ()).unwrap();
        let bb = kurbo::Shape::bounding_box(&out[0].to_kurbo());
        // The outer miter point is at (1.1, -0.1).
        assert!((bb.x1 - 1.1).abs() < 1e-9, "{bb:?}");
        assert!((bb.y0 + 0.1).abs() < 1e-9, "{bb:?}");
    }

    #[test]
    fn tangent_override_shears_the_stroke() {
        let mut curve = s_curve();
        // The curve is leaving the start at some direction; override it to
        // the x axis.
        curve.tangents.insert(0, Point2D::new(1.0, 0.0));
        let plain = stroke_spiro_to_cubic(&s_curve(), 0.1, &mut ()).unwrap();
        let sheared = stroke_spiro_to_cubic(&curve, 0.1, &mut ()).unwrap();
        assert_ne!(plain[0].start, sheared[0].start);
        // The start moves along the tangent only, so the width perpendicular to
        // the curve is retained.
        let tan = unit_tangents(centerline(&curve)[0]).0;
        let moved = sheared[0].start - plain[0].start;
        assert!(moved.hypot() > 1e-3);
        assert!(moved.cross(tan).abs() < 1e-9, "{moved:?}");
    }
}
