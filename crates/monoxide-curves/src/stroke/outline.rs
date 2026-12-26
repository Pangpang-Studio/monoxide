//! Stroke Spiro and Bézier centerlines into filled contours.
//!
//! The spiro curve is first converted into cubic beziers. Each side of the
//! stroke is then the offset of these beziers (see [`super::offset`]), with an
//! offset profile interpolated from the per-knot stroke attributes, and the
//! offset segments joined at corners (see [`super::join`]).

use std::collections::BTreeMap;

use itertools::Itertools;
use kurbo::{BezPath, ParamCurve, ParamCurveArclen, PathEl, PathSeg, Point};
use monoxide_spiro::SpiroCpTy;

use super::{
    cap::{Cap, cut_edge},
    ensure_single_piece,
    join::{Corner, is_corner},
    offset::{Hermite, OffsetProfile, SegExt},
    sweep,
    widths::knot_values,
};
use crate::{
    CubicBezier, SpiroCurve, convert,
    debug::{CurveDebugger, DebugPointKind},
    error::{Error, Result},
    spiro::{default_alignment, default_width_factor},
};

impl SpiroCurve {
    /// Strokes a spiro curve, returning the outline as closed cubic contours.
    pub fn stroke_to_cubic(
        &self,
        width: f64,
        dbg: &mut impl CurveDebugger,
    ) -> Result<Vec<CubicBezier>> {
        Ok(self.stroke_with_centerline(width, dbg)?.1)
    }

    /// Return the solved centerline as well for construction previews.
    pub fn stroke_with_centerline(
        &self,
        width: f64,
        dbg: &mut impl CurveDebugger,
    ) -> Result<(CubicBezier, Vec<CubicBezier>)> {
        ensure_single_piece(&self.points)?;
        let is_closed = self.points[0].ty != SpiroCpTy::Open;

        let (curves, indices) = convert::spiro_to_cube_with_indices(&self.points)?;
        let Ok([cubic]) = <[_; 1]>::try_from(curves) else {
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
        // The final bound represents the unmarked open end or the closing span.
        bounds.push(cubic.segment_count());
        if bounds.len() != self.len() + usize::from(is_closed) {
            return Err(Error::internal(
                "spiro knot indices do not match the control points",
            ));
        }
        let segs = cubic.segment_iter().map(PathSeg::from).collect_vec();
        let profiles = self.profiles(width, &segs, &bounds, is_closed);
        for (i, cp) in self.points.iter().enumerate() {
            dbg.point(
                DebugPointKind::Curve,
                cp.proj(Point::new),
                format_args!("spiro({i})"),
            );
        }
        let outline = stroke(&segs, &bounds, &profiles, is_closed, Some(self), dbg);
        Ok((cubic, outline))
    }

    fn profiles(
        &self,
        width: f64,
        segs: &[PathSeg],
        bounds: &[usize],
        is_closed: bool,
    ) -> Vec<OffsetProfile> {
        if self.width_factors.values().all_equal() && self.alignment.values().all_equal() {
            let first = |map: &BTreeMap<usize, f64>, default| {
                map.values().next().copied().unwrap_or(default)
            };
            let profile = OffsetProfile::uniform(
                width * first(&self.width_factors, default_width_factor()),
                first(&self.alignment, default_alignment()),
            );
            return vec![profile; segs.len()];
        }
        let seg_lens = segs.iter().map(|s| s.arclen(1e-7)).collect_vec();
        let span_lens = bounds
            .iter()
            .tuple_windows()
            .map(|(&w0, &w1)| seg_lens[w0..w1].iter().sum())
            .collect_vec();
        let values = |map, default| knot_values(map, self.len(), default, is_closed, &span_lens);
        let mut widths = values(&self.width_factors, default_width_factor());
        for w in &mut widths {
            *w *= width;
        }
        let alignments = values(&self.alignment, default_alignment());
        let width_slopes = knot_slopes(&widths, &span_lens, is_closed);
        let alignment_slopes = knot_slopes(&alignments, &span_lens, is_closed);

        let mut profiles = vec![OffsetProfile::uniform(0., 0.); segs.len()];
        for (span, (&lo, &hi)) in bounds.iter().tuple_windows().enumerate() {
            let next = (span + 1) % self.len();
            let len = span_lens[span];
            if len == 0. {
                continue;
            }
            let hermite = |values: &[_], slopes: &[_]| Hermite {
                p0: values[span],
                m0: slopes[span] * len,
                p1: values[next],
                m1: slopes[next] * len,
            };
            let width = hermite(&widths, &width_slopes);
            let alignment = hermite(&alignments, &alignment_slopes);
            let mut done = 0.;
            for seg in lo..hi {
                let (u0, u1) = (done / len, (done + seg_lens[seg]) / len);
                done += seg_lens[seg];
                profiles[seg] = OffsetProfile {
                    length: seg_lens[seg],
                    width: width.restrict(u0, u1),
                    alignment: alignment.restrict(u0, u1),
                };
            }
        }
        profiles
    }
}

impl CubicBezier {
    /// Stroke each segment as a span, including the implicit closing line.
    pub fn stroke_to_cubic(&self, width: f64, dbg: &mut impl CurveDebugger) -> Vec<CubicBezier> {
        let segs = self
            .to_kurbo()
            .segments()
            .filter(|s| s.start() != s.end() || s.arclen(1e-7) > 0.)
            .collect_vec();
        let bounds = (0..=segs.len()).collect_vec();
        let profiles = vec![OffsetProfile::uniform(width, default_alignment()); segs.len()];
        stroke(&segs, &bounds, &profiles, self.closed, None, dbg)
    }
}

fn draw_span(segs: &[PathSeg], profiles: &[OffsetProfile]) -> [BezPath; 2] {
    let mut edges = [BezPath::new(), BezPath::new()];
    for (&seg, &profile) in segs.iter().zip(profiles) {
        for (edge, side) in edges.iter_mut().zip([profile, profile.right()]) {
            if edge.elements().is_empty() {
                edge.move_to(side.applied_seg_start(&seg));
            }
            side.draw(seg, edge);
        }
    }
    edges
}

fn join_sides(sides: &mut [BezPath; 2], last: PathSeg, next: PathSeg, profile: OffsetProfile) {
    let tan_in = last.tangents().1;
    let tan_out = next.tangents().0;
    if !is_corner(tan_in, tan_out) {
        return;
    }
    for (path, side) in sides.iter_mut().zip([profile, profile.right()]) {
        let distance = side.normal(1.);
        Corner {
            tip_in: path.current_position().unwrap(),
            tip_out: next.start() + tan_out.turn_90() * distance,
            tan_in,
            tan_out,
            pivot: last.end(),
            distance,
        }
        .draw(path);
    }
}

fn stroke(
    segs: &[PathSeg],
    bounds: &[usize],
    profiles: &[OffsetProfile],
    closed: bool,
    spiro: Option<&SpiroCurve>,
    dbg: &mut impl CurveDebugger,
) -> Vec<CubicBezier> {
    if segs.is_empty() {
        return vec![];
    }
    let mut sides = [BezPath::new(), BezPath::new()];
    let mut folds = BezPath::new();
    let single = bounds.len() == 2 && !closed;
    for (i, &[lo, hi]) in bounds.array_windows().enumerate() {
        if lo == hi {
            continue;
        }
        let first = segs[lo];
        let last = segs[hi - 1];
        let mut edges = draw_span(&segs[lo..hi], &profiles[lo..hi]);
        // A cut can consume several fitted cubics. Cut each full span
        // before joining it to its neighbors.
        let mut end_cut = false;
        if let Some(curve) = spiro {
            let next = (i + 1) % curve.len();
            let heading = |k| curve.tangents.get(&k).map(|p| p.to_vec2());
            let (start, end) = (heading(i), heading(next));
            end_cut = end.is_some();
            if start.is_some() || end_cut {
                let start = Cap::new(curve.points[i].proj(Point::new), first.tangents().0, start);
                let end = Cap::new(curve.points[next].proj(Point::new), -last.tangents().1, end);
                for edge in &mut edges {
                    cut_edge(edge, start, end);
                }
            }
        }
        for edge in &edges {
            dbg.line(
                first.start(),
                edge.elements()[0].end_point().unwrap(),
                format_args!(""),
            );
        }

        // Simple spans can still cross one another, e.g. in a figure eight.
        let curved = segs[lo..hi].iter().any(|s| matches!(s, PathSeg::Cubic(_)));
        let simple = (single || curved) && sweep::simple_span(&edges);
        if single && simple {
            let [mut left, right] = edges;
            close_open_stroke(&mut left, &right);
            return vec![CubicBezier::from_kurbo(&left)];
        }
        if curved && !simple {
            sweep::collect_folded_ink(&edges, &mut folds);
        }

        for (path, edge) in sides.iter_mut().zip(edges) {
            let tip_out = edge.elements()[0].end_point().unwrap();
            if path.elements().is_empty() {
                path.move_to(tip_out);
            } else if path.current_position().unwrap().distance(tip_out) > 1e-8 {
                path.line_to(tip_out);
            }
            path.extend(edge.iter().skip(1));
        }
        if !end_cut && (hi < segs.len() || closed) {
            join_sides(&mut sides, last, segs[hi % segs.len()], profiles[hi - 1]);
        }
    }
    let [mut left, mut right] = sides;
    let outlines = if closed {
        left.close_path();
        right.close_path();
        vec![left, right.reverse_subpaths()]
    } else {
        close_open_stroke(&mut left, &right);
        vec![left]
    };
    sweep::filled_contours(&outlines, &folds)
}

pub(super) fn close_open_stroke(left: &mut BezPath, right: &BezPath) {
    for el in right.reverse_subpaths().into_elements() {
        match el {
            PathEl::MoveTo(p) => left.line_to(p),
            el => left.push(el),
        }
    }
    left.line_to(left.elements()[0].end_point().unwrap());
    left.close_path();
}

/// The slope (per unit of arclength) of a monotone cubic interpolant through
/// the knot values, at each knot. Extrema get a flat slope, so that the
/// interpolation does not overshoot or wobble.
fn knot_slopes(values: &[f64], span_lens: &[f64], is_closed: bool) -> Vec<f64> {
    let n = values.len();
    let secant = |span: usize| {
        if span_lens[span] == 0. {
            0.
        } else {
            (values[(span + 1) % n] - values[span]) / span_lens[span]
        }
    };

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
    use kurbo::{ParamCurveArclen, ParamCurveDeriv, ParamCurveNearest, Shape};
    use monoxide_spiro::{SpiroCp, SpiroCpTy, SpiroCpTy::*};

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

    fn assert_on_outline(outlines: &[CubicBezier], expected: Point) {
        let distance = outlines
            .iter()
            .flat_map(|c| c.segment_iter().map(PathSeg::from))
            .map(|s| s.nearest(expected, 1e-9).distance_sq.sqrt())
            .fold(f64::INFINITY, f64::min);
        assert!(
            distance < 2e-5,
            "{expected:?} is {distance} from the outline"
        );
    }

    #[test]
    fn a_line_can_vary_both_width_and_alignment() {
        let mut curve = SpiroCurve::from(vec![Open.at((0., 0.)), EndOpen.at((1., 0.))]);
        curve.width_factors.extend([(0, 0.5), (1, 1.5)]);
        curve.alignment.extend([(0, 0.25), (1, 0.75)]);
        let outline = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        // Halfway along the line the full width is 0.1 and centered.
        for y in [-0.05, 0.05] {
            assert_on_outline(&outline, (0.5, y).into());
        }
    }

    // With only two anchors each profile is linear in distance, even
    // when Spiro subdivides the centerline into several cubics.
    #[test]
    fn curved_stroke_tracks_two_independent_profiles() {
        let mut curve = SpiroCurve::from(vec![
            Open.at((0., 0.)),
            G4.at((0.3, 0.4)),
            G4.at((0.8, 0.15)),
            EndOpen.at((1.2, 0.6)),
        ]);
        curve.width_factors.extend([(0, 0.5), (3, 1.5)]);
        curve.alignment.extend([(0, -0.25), (3, 1.25)]);
        let outline = curve.stroke_to_cubic(0.04, &mut ()).unwrap();
        let segments = centerline(&curve);
        let length: f64 = segments.iter().map(|s| s.arclen(1e-10)).sum();
        let mut travelled = 0.;
        for seg in segments {
            for t in [0.17, 0.49, 0.83] {
                let u = (travelled + seg.subsegment(0.0..t).arclen(1e-10)) / length;
                let width = 0.04 * (0.5 + u);
                let alignment = -0.25 + 1.5 * u;
                let normal = seg
                    .to_cubic()
                    .deriv()
                    .eval(t)
                    .to_vec2()
                    .normalize()
                    .turn_90();
                for side in [alignment, alignment - 1.] {
                    assert_on_outline(&outline, seg.eval(t) + normal * (width * side));
                }
            }
            travelled += seg.arclen(1e-10);
        }
    }

    #[test]
    fn diagonal_caps_keep_the_requested_heading_and_normal_width() {
        let mut curve = SpiroCurve::from(vec![
            SpiroCpTy::Open.at((0., 0.)),
            SpiroCpTy::EndOpen.at((3., 4.)),
        ]);
        curve
            .tangents
            .extend([(0, (0., 1.).into()), (1, (0., -1.).into())]);
        curve.alignment.insert(0, 0.25);
        let outline = curve.stroke_to_cubic(0.8, &mut ()).unwrap();
        assert_eq!(outline[0].segment_count(), 4);
        for (x, y) in [(0., 0.), (3., 4.)] {
            for dx in [-0.25, 0.75] {
                assert_on_outline(&outline, Point::new(x + dx, y));
            }
        }
        assert!((outline[0].to_kurbo().area() + 4.).abs() < 1e-6);
    }

    // A tilted cap used to move an entire span's edge tangentially. Its inner
    // endpoint must be on the original offset, and its cut line must pass
    // through the authored knot.
    #[test]
    fn oblique_cap_intersects_the_curved_edge() {
        let mut curve = SpiroCurve::from(vec![
            Open.at((0., 0.)),
            G4.at((0.4, 0.4)),
            EndOpen.at((0.8, 0.)),
        ]);
        let center = crate::convert::spiro_to_cube(&curve.points)
            .unwrap()
            .remove(0);
        let seg = PathSeg::from(center.segment(0).unwrap());
        let tan = seg.tangents().0;
        let normal = tan.turn_90();
        // Choose a point on the inner offset and aim the cut through it.
        let right = |t| {
            seg.eval(t)
                - seg
                    .to_cubic()
                    .deriv()
                    .eval(t)
                    .to_vec2()
                    .normalize()
                    .turn_90()
                    * 0.05
        };
        let hit = right(0.25);
        let heading = (hit - center.start).turn_90().normalize();
        curve.tangents.insert(0, heading.to_point());
        let outline = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        assert_on_outline(&outline, hit);
        assert_on_outline(&outline, right(0.75));
        let extension = 0.05 * heading.dot(normal) / heading.dot(tan);
        assert_on_outline(&outline, center.start + normal * 0.05 - tan * extension);
        let cap = outline[0].segment_iter().any(|s| {
            s.rest.is_line()
                && (s.start - center.start).dot(heading).abs() < 1e-8
                && (s.rest.last_point() - center.start).dot(heading).abs() < 1e-8
                && s.start.distance(s.rest.last_point()) > 0.09
        });
        assert!(cap);
    }

    #[test]
    fn short_stroke_can_be_cut_on_the_opposite_extension() {
        let mut curve = SpiroCurve::from(vec![Open.at((0., 0.)), EndOpen.at((0.1, 0.))]);
        let heading = kurbo::Vec2::new(1., 1.).normalize().to_point();
        curve.tangents.extend([(0, heading), (1, heading)]);
        let outline = curve.stroke_to_cubic(0.5, &mut ()).unwrap();
        assert_eq!(outline.len(), 1);
        assert!((outline[0].to_kurbo().area() + 0.05).abs() < 1e-8);
        for p in [(-0.25, 0.25), (-0.15, 0.25), (0.25, -0.25), (0.35, -0.25)] {
            assert_on_outline(&outline, p.into());
        }
    }

    #[test]
    fn heading_at_a_corner_cuts_both_spans_on_the_same_line() {
        let mut curve = SpiroCurve::from(vec![
            Open.at((0., 0.)),
            Corner.at((0.5, 1.)),
            EndOpen.at((1., 0.)),
        ]);
        curve.tangents.insert(1, (0., 1.).into());
        curve.alignment.insert(1, 0.25);
        let outline = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        assert_eq!(outline.len(), 1);
        assert!((outline[0].to_kurbo().bounding_box().y1 - 1.).abs() < 2e-6);
        assert_on_outline(&outline, (0.5, 1.).into());
    }

    #[test]
    fn width_and_alignment_have_smooth_maxima() {
        for vary_width in [true, false] {
            let mut curve = SpiroCurve::from(vec![
                Open.at((0., 0.)),
                G4.at((0.5, 0.)),
                EndOpen.at((1., 0.)),
            ]);
            let values = if vary_width {
                &mut curve.width_factors
            } else {
                &mut curve.alignment
            };
            values.extend([(0, 0.5), (1, 1.5), (2, 0.5)]);
            let outline = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
            let edge = outline[0].to_kurbo();
            let (a, b) = edge.segments().take(2).collect_tuple().unwrap();
            assert_eq!(a.end(), b.start());
            assert!(a.tangents().1.y.abs() < 1e-9);
            assert!(b.tangents().0.y.abs() < 1e-9);
        }
    }

    #[test]
    fn right_angle_keeps_fractional_miter_and_zero_width_tip() {
        let mut curve = SpiroCurve::from(vec![
            Open.at((0., 0.)),
            Corner.at((1., 0.)),
            EndOpen.at((1., 1.)),
        ]);
        curve.alignment.insert(0, 0.25);
        curve.width_factors.extend([(1, 1.), (2, 0.)]);
        let outline = curve.stroke_to_cubic(0.4, &mut ()).unwrap();
        for p in [(0.9, 0.1), (1.3, -0.3), (1., 1.)] {
            assert_on_outline(&outline, p.into());
        }
    }

    #[test]
    fn self_crossing_stroke_fills_the_intersection_once() {
        let curve = SpiroCurve::from(vec![
            Open.at((-1., -1.)),
            Corner.at((1., 1.)),
            Corner.at((-1., 1.)),
            EndOpen.at((1., -1.)),
        ]);
        let outline = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        let winding: i32 = outline
            .iter()
            .map(|o| o.to_kurbo().winding(Point::ORIGIN))
            .sum();
        assert_eq!(winding, -1);
    }

    #[test]
    fn cubic_input_handles_repeated_handles_and_an_implicit_closing_edge() {
        use crate::CubicSegment::{Curve, Line};
        let origin = Point::ORIGIN;
        let mut curve = CubicBezier {
            start: origin,
            segments: vec![
                Line(origin),
                Curve(origin, (0.8, 1.).into(), (1., 1.).into()),
                Line((1., 0.).into()),
            ],
            closed: true,
        };
        let outline = curve.stroke_to_cubic(0.04, &mut ());
        assert_eq!(outline.len(), 2);
        assert_on_outline(&outline, (0.5, -0.02).into());
        assert!(
            outline
                .iter()
                .all(|c| c.closed && c.iter().all(|(_, p)| p.is_finite()))
        );
        curve.segments.clear();
        assert!(curve.stroke_to_cubic(0.04, &mut ()).is_empty());
    }

    #[test]
    fn a_wide_circular_stroke_fills_its_counter() {
        let path = kurbo::Circle::new(Point::ORIGIN, 0.1).to_path(1e-6);
        let circle = CubicBezier::from_kurbo(&path);
        for curve in [&circle, &circle.reversed()] {
            for (width, contours, center_winding) in [(0.1, 2, 0), (0.3, 1, -1)] {
                let outline = curve.stroke_to_cubic(width, &mut ());
                let winding = |p| outline.iter().map(|c| c.to_kurbo().winding(p)).sum::<i32>();
                assert_eq!(winding(Point::ORIGIN), center_winding);
                assert_eq!(outline.len(), contours);
                assert_eq!(winding((0.1, 0.).into()), -1);
                assert_eq!(winding((0.3, 0.).into()), 0);
            }
        }
    }

    #[test]
    fn a_stroke_beyond_the_center_of_a_bend_keeps_its_hole() {
        let mut curve = SpiroCurve::from(vec![
            G4.at((0.1, 0.)),
            G4.at((0., 0.1)),
            G4.at((-0.1, 0.)),
            G4.at((0., -0.1)),
        ]);
        // Both edges pass the center. Their distances from it are 0.1 and 0.2.
        curve.alignment.insert(0, 3.);
        let outline = curve.stroke_to_cubic(0.1, &mut ()).unwrap();
        let winding = |p| outline.iter().map(|c| c.to_kurbo().winding(p)).sum::<i32>();
        assert_eq!(outline.len(), 2);
        assert_eq!(winding(Point::ORIGIN), 0);
        assert_eq!(winding((0.15, 0.).into()), -1);
        assert_eq!(winding((0.25, 0.).into()), 0);
    }
}
