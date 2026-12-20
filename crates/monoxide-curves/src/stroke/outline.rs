//! Assemble the fitted edges of consecutive spans into filled contours.

use std::ops::Range;

use itertools::Itertools;
use kurbo::{BezPath, ParamCurve, PathSeg, Point, Vec2};

use super::{
    cap::{Cap, cut_edge},
    ensure_single_piece,
    offset::ACCURACY,
    sweep,
    widths::{Profile, Section},
};
use crate::{
    CubicBezier, CubicSegment, SpiroCurve, convert,
    cube::unit_tangent,
    debug::{CurveDebugger, DebugPointKind},
    error::{Error, Result},
    spiro::default_alignment,
};

impl SpiroCurve {
    /// Stroke a single Spiro contour. Width and alignment interpolate
    /// independently by distance along the solved centerline.
    pub fn stroke_to_cubic(
        &self,
        width: f64,
        dbg: &mut impl CurveDebugger,
    ) -> Result<Vec<CubicBezier>> {
        Ok(self.stroke_with_centerline(width, dbg)?.1)
    }

    /// Also return the solved centerline for the playground's construction
    /// view.
    pub fn stroke_with_centerline(
        &self,
        width: f64,
        dbg: &mut impl CurveDebugger,
    ) -> Result<(CubicBezier, Vec<CubicBezier>)> {
        ensure_single_piece(&self.points)?;
        let (curves, markers) = convert::spiro_to_cube_with_indices(&self.points)?;
        let Ok([cubic]) = <[_; 1]>::try_from(curves) else {
            return Err(Error::SpiroBroken);
        };
        // Markers identify the first segment leaving each knot. The final
        // bound closes the last span, or stands for the unmarked open end.
        let mut bounds = markers.into_iter().map(|m| m.segment_index).collect_vec();
        bounds.push(cubic.segment_count());
        if bounds.len() != self.len() + usize::from(cubic.closed) {
            return Err(Error::internal("expected one cubic index per Spiro knot"));
        }
        let segments = cubic.segment_iter().map(PathSeg::from).collect_vec();
        let profile = Profile::spiro(self, width, &segments, &bounds, cubic.closed);
        for (i, cp) in self.points.iter().enumerate() {
            dbg.point(
                DebugPointKind::Curve,
                cp.proj(Point::new),
                format_args!("spiro({i})"),
            );
        }
        let knots = self.points.iter().enumerate().map(|(i, cp)| Knot {
            point: cp.proj(Point::new),
            heading: self.tangents.get(&i).map(|h| h.to_vec2()),
        });
        // Only a closed path has a final range that wraps to the first knot.
        let spans = bounds
            .array_windows()
            .zip(knots.circular_tuple_windows())
            .filter_map(|(&[a, b], (start, end))| Span::new(&segments, a..b, start, end))
            .collect();
        let contours = outline(spans, &profile, cubic.closed, dbg);
        Ok((cubic, contours))
    }
}

impl CubicBezier {
    /// Stroke a cubic path with centered alignment and butt caps.
    pub fn stroke_to_cubic(&self, width: f64, dbg: &mut impl CurveDebugger) -> Vec<CubicBezier> {
        // Kurbo's segment iterator includes an implicit closing line.
        let segments = self.to_kurbo().segments().collect_vec();
        let knot = |point| Knot {
            point,
            heading: None,
        };
        let spans = segments
            .iter()
            .enumerate()
            .filter_map(|(i, seg)| {
                Span::new(&segments, i..i + 1, knot(seg.start()), knot(seg.end()))
            })
            .collect_vec();
        let profile = Profile::Uniform(Section {
            width,
            alignment: default_alignment(),
        });
        outline(spans, &profile, self.closed, dbg)
    }
}

#[derive(Clone, Copy)]
struct Knot {
    point: Point,
    heading: Option<Vec2>,
}

struct Span<'a> {
    segments: &'a [PathSeg],
    first: usize,
    start: Knot,
    end: Knot,
    incoming: Vec2,
    outgoing: Vec2,
}

impl<'a> Span<'a> {
    fn new(path: &'a [PathSeg], range: Range<usize>, start: Knot, end: Knot) -> Option<Self> {
        let first = range.start;
        let segments = &path[range];
        // Skip empty spans and take the directions of the first and last
        // nonconstant segments when a knot has repeated handles.
        let incoming = segments.iter().find_map(|&s| unit_tangent(s, 0.))?;
        let outgoing = segments.iter().rev().find_map(|&s| unit_tangent(s, 1.))?;
        Some(Self {
            segments,
            first,
            start,
            end,
            incoming,
            outgoing,
        })
    }

    fn fit(&self, profile: &Profile) -> [CubicBezier; 2] {
        let section = profile.at(self.first);
        let mut edges = [0., 1.].map(|side| CubicBezier {
            start: self.segments[0].start()
                + self.incoming.turn_90() * (section.width * (section.alignment - side)),
            segments: vec![],
            closed: false,
        });
        for (i, &seg) in self.segments.iter().enumerate() {
            if seg.start() != seg.end() || unit_tangent(seg, 0.).is_some() {
                profile.draw(self.first + i, seg, &mut edges);
            }
        }
        // A cut can remove several fitted pieces, so apply it to the entire span.
        if self.start.heading.is_some() || self.end.heading.is_some() {
            let start = Cap::new(self.start.point, self.incoming, self.start.heading);
            let end = Cap::new(self.end.point, -self.outgoing, self.end.heading);
            for edge in &mut edges {
                cut_edge(edge, start, end);
            }
        }
        edges
    }
}

fn set_join_headings(spans: &mut [Span], closed: bool) {
    // Set each unmarked join once. For a turn through θ the miter scales
    // by 1/cos(θ/2). Beyond four times the offset leave a bevel instead.
    const MITER_LIMIT: f64 = 4.;
    let start = if closed { 0 } else { 1 };
    for i in start..spans.len() {
        let prev = if i == 0 { spans.len() - 1 } else { i - 1 };
        let a = spans[prev].outgoing;
        let b = spans[i].incoming;
        let dot = a.dot(b);
        if 1. + dot >= 2. / MITER_LIMIT.powi(2) && dot < 1. - 1e-8 {
            let bisector = (a + b).normalize();
            spans[prev].end.heading.get_or_insert(bisector);
            spans[i].start.heading.get_or_insert(bisector);
        }
    }
}

fn outline(
    mut spans: Vec<Span>,
    profile: &Profile,
    closed: bool,
    dbg: &mut impl CurveDebugger,
) -> Vec<CubicBezier> {
    set_join_headings(&mut spans, closed);
    let single = !closed && spans.len() == 1;
    let mut folded_ink = BezPath::new();
    let mut sides: Option<[CubicBezier; 2]> = None;
    for span in spans {
        let edges = span.fit(profile);
        for edge in &edges {
            dbg.line(span.start.point, edge.start, format_args!(""));
        }

        // Different spans can cross even if each is simple (as in 8).
        let curved = span.segments.iter().any(|s| !matches!(s, PathSeg::Line(_)));
        let simple = (single || curved) && sweep::simple_span(&edges);
        if single && simple {
            return close_sides(edges, false);
        }
        if curved && !simple {
            sweep::collect_folded_ink(&edges, &mut folded_ink);
        }

        let Some(paths) = &mut sides else {
            sides = Some(edges);
            continue;
        };
        for (path, edge) in paths.iter_mut().zip(edges) {
            // Distinct endpoints at a bevel form the two ends of its flat face.
            if path.end().distance(edge.start) > ACCURACY * 0.01 {
                path.segments.push(CubicSegment::Line(edge.start));
            }
            path.segments.extend(edge.segments);
        }
    }
    let Some(sides) = sides else { return vec![] };
    sweep::filled_contours(close_sides(sides, closed), &folded_ink)
}

// The two sides run in travel order. Reverse the right side so the loops
// wind oppositely, or join them through the caps for an open stroke.
fn close_sides([mut left, right]: [CubicBezier; 2], closed: bool) -> Vec<CubicBezier> {
    let right = right.reversed();
    let mut outlines = if closed {
        vec![left, right]
    } else {
        left.segments.push(CubicSegment::Line(right.start));
        left.segments.extend(right.segments);
        vec![left]
    };
    for outline in &mut outlines {
        outline.closed = true;
        // TrueType omits the final on-curve point of a closed contour.
        if outline.end() != outline.start {
            outline.segments.push(CubicSegment::Line(outline.start));
        }
    }
    outlines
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

    // Check the interior of each cubic, where re-solving a Spiro through
    // displaced knots used to lose both the width and the alignment.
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
        let tan = center.tangent_at(0, 0.).unwrap();
        let normal = center.normal_at(0, 0.).unwrap();
        // Choose a point on the inner offset and aim the cut through it.
        let right = |t| center.point_at(0, t) - center.normal_at(0, t).unwrap() * 0.05;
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
    fn a_miter_keeps_the_varying_offset_on_its_incident_line() {
        let mut curve = SpiroCurve::from(vec![
            Open.at((0., 0.)),
            Corner.at((1., 0.)),
            EndOpen.at((1., 1.)),
        ]);
        curve.alignment.extend([(0, 0.1), (1, 0.9)]);
        let outline = curve.stroke_to_cubic(0.2, &mut ()).unwrap();
        for x in [0.25, 0.5, 0.75] {
            let left = 0.2 * (0.1 + 0.8 * x);
            assert_on_outline(&outline, (x, left).into());
            assert_on_outline(&outline, (x, left - 0.2).into());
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
