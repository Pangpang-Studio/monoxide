//! Intersect the offset edges with terminal cut lines. Both cuts pass through
//! the original centerline endpoints.
//!
//! Each cap uses its own inward direction. Signed distance is zero on the cut
//! and positive on the side we keep. An oblique cut can put one edge endpoint
//! inside and the other outside. Extend the inside edge back to the line and
//! trim the outside edge at its first contact when walking into the span.

use kurbo::{Affine, Line, ParamCurve, ParamCurveExtrema, PathSeg, Point, Vec2};

use super::offset::ACCURACY;
use crate::{CubicBezier, CubicSegment, cube::unit_tangent};

#[derive(Clone, Copy)]
pub(super) struct Cap {
    center: Point,
    inward: Vec2,
    normal: Vec2,
}

impl Cap {
    pub fn new(center: Point, inward: Vec2, heading: Option<Vec2>) -> Self {
        // A cut parallel to the stroke cannot span its width. Use a butt
        // cap in that limit. Reversing an authored heading gives the same cut.
        let normal = heading
            .filter(|h| h.dot(inward).abs() > 1e-8)
            .map_or(inward, |h| h * h.dot(inward).signum());
        Self {
            center,
            inward,
            normal,
        }
    }

    fn distance(&self, p: Point) -> f64 {
        (p - self.center).dot(self.normal)
    }

    // Construct the point in the cut's local frame so axis-aligned caps
    // share the authored coordinate exactly when glyph parts meet.
    fn project(&self, p: Point) -> Point {
        let axis = self.normal.turn_90();
        self.center + axis * ((p - self.center).dot(axis) / axis.hypot2())
    }

    // Each step along the tangent changes signed distance by T · N.
    fn intersect(&self, p: Point, tangent: Vec2) -> Option<Point> {
        let dot = tangent.dot(self.normal);
        (dot > 1e-8).then(|| self.project(p - tangent * (self.distance(p) / dot)))
    }

    fn extension(&self, seg: PathSeg) -> Option<PathSeg> {
        let p = seg.start();
        if self.distance(p) <= ACCURACY * 0.01 {
            return None;
        }
        // Continue the edge tangent, including any taper.
        let tip = unit_tangent(seg, 0.)
            .and_then(|t| self.intersect(p, t))
            .or_else(|| self.intersect(p, self.inward))?;
        Some(PathSeg::Line(Line::new(tip, p)))
    }

    /// Search monotone intervals of signed distance in traversal order.
    /// Bracketing also handles a quadratic taper encoded as a cubic, where
    /// roundoff in the leading power coefficient can spoil a cubic root.
    fn crossing(&self, segments: impl Iterator<Item = PathSeg>) -> Option<(usize, f64)> {
        // Project onto the cut normal. Between extrema the distance is
        // monotone, even if the curve crosses twice with both ends outside.
        let projection = Affine::new([self.normal.x, 0., self.normal.y, 0., 0., 0.]);
        for (i, seg) in segments.enumerate() {
            let mut start = self.distance(seg.start());
            if start >= -ACCURACY * 0.01 {
                return Some((i, 0.));
            }
            for range in (projection * seg).extrema_ranges() {
                let (lo, hi) = (range.start, range.end);
                let distance = self.distance(seg.eval(hi));
                // Touching the line at an extremum also counts as a cut,
                // even when the distance has the same sign on both sides.
                if distance.abs() <= 1e-13 {
                    return Some((i, hi));
                }
                if distance > 0. {
                    let t = kurbo::common::solve_itp(
                        |t| self.distance(seg.eval(t)),
                        lo,
                        hi,
                        1e-15,
                        1,
                        0.2 / (hi - lo),
                        start,
                        distance,
                    );
                    return Some((i, t));
                }
                start = distance;
            }
        }
        None
    }

    fn line(&self) -> Line {
        Line::new(self.center, self.center + self.normal.turn_90())
    }
}

pub(super) fn cut_edge(edge: &mut CubicBezier, start: Cap, end: Cap) {
    // A straight edge meets both cuts on the same line, even when the
    // intersection lies beyond the opposite end. Keep just its two tips.
    if let [CubicSegment::Line(tip)] = &mut edge.segments[..] {
        let direction = (*tip - edge.start).normalize();
        if let Some(a) = start.intersect(edge.start, direction)
            && let Some(b) = end.intersect(*tip, -direction)
            && (b - a).dot(direction) > 0.
        {
            edge.start = a;
            *tip = b;
            return;
        }
    }

    let mut segments: Vec<_> = edge.segment_iter().map(PathSeg::from).collect();
    // Extend both ends before trimming. On a short stroke one cap can meet
    // the tangent extension from the other end.
    if let Some(extension) = end.extension(segments.last().unwrap().reverse()) {
        segments.push(extension.reverse());
    }
    if let Some(extension) = start.extension(segments[0]) {
        segments.insert(0, extension);
    }

    // Each end owns its nearest contact in traversal order. Convert the end
    // result back to forward (segment, parameter) coordinates so the pair
    // bounds the exact portion of the fitted edge to retain.
    let first = start.crossing(segments.iter().copied());
    let last = end
        .crossing(segments.iter().rev().map(PathSeg::reverse))
        .map(|(i, t)| (segments.len() - 1 - i, 1. - t));
    edge.segments.clear();
    let Some(((first, from), (last, to))) = first.zip(last).filter(|(a, b)| a <= b) else {
        // The cuts leave no interval of this edge to retain. This can happen
        // on the inside of a sharp join. Collapse the side to the point where
        // the cut lines meet, keeping its start if the lines are parallel.
        edge.start = start
            .line()
            .crossing_point(end.line())
            .unwrap_or(edge.start);
        return;
    };

    edge.start = start.project(segments[first].eval(from));
    for (i, &seg) in segments.iter().enumerate().take(last + 1).skip(first) {
        let t0 = if i == first { from } else { 0. };
        let t1 = if i == last { to } else { 1. };
        if t0 == t1 {
            continue;
        }
        let segment = if (t0, t1) == (0., 1.) {
            seg
        } else {
            seg.subsegment(t0..t1)
        };
        edge.segments.push(match segment {
            PathSeg::Line(l) => CubicSegment::Line(l.p1),
            PathSeg::Cubic(c) => CubicSegment::Curve(c.p1, c.p2, c.p3),
            PathSeg::Quad(_) => unreachable!("stroke edges contain only cubics and lines"),
        });
    }
    if let Some(CubicSegment::Line(p) | CubicSegment::Curve(_, _, p)) = edge.segments.last_mut() {
        *p = end.project(*p);
    }
}

#[test]
fn first_crossing_with_both_ends_outside() {
    let cap = Cap::new(Point::ORIGIN, Vec2::new(1., 0.), None);
    let edge = kurbo::CubicBez::new((-1., 0.), (1., 1.), (1., 2.), (-1., 3.));
    let (_, t) = cap.crossing([PathSeg::Cubic(edge)].into_iter()).unwrap();
    assert!(t < 0.5);
    assert!(edge.eval(t).x.abs() < 1e-12);
}
