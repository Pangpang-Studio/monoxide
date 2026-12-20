//! Fit both edges of a segment from the same centerline samples.

use kurbo::{CubicBez, ParamCurve, ParamCurveArclen, ParamCurveDeriv, PathSeg, Point, Vec2};

use super::widths::{Profile, Section};
use crate::{CubicBezier, CubicSegment, cube::unit_tangent};

/// In em units, about 0.02 of a grid unit at 2048 units per em.
pub(super) const ACCURACY: f64 = 1e-5;

struct Offset {
    segment: PathSeg,
    start: Section,
    end: Section,
    length: f64,
}

#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    edges: [(Point, Vec2); 2],
}

impl Profile {
    pub fn draw(&self, i: usize, segment: PathSeg, edges: &mut [CubicBezier; 2]) {
        let start = self.at(i);
        let end = self.at(i + 1);
        // On a line the product of width and alignment is at most quadratic.
        // If either is constant the edge is itself a line.
        if let PathSeg::Line(line) = segment
            && (start.width == end.width || start.alignment == end.alignment)
        {
            let normal = (line.p1 - line.p0).normalize().turn_90();
            for (side, edge) in edges.iter_mut().enumerate() {
                let p = line.p1 + normal * (end.width * (end.alignment - side as f64));
                edge.segments.push(CubicSegment::Line(p));
            }
            return;
        }
        let length = match self {
            Profile::Uniform(_) => 0.,
            Profile::Varying { lengths, .. } => lengths[i],
        };
        let offset = Offset {
            segment,
            start,
            end,
            length,
        };
        offset.fit([0., 0.5, 1.].map(|t| offset.sample(t)), [true; 2], 0, edges);
    }
}

impl Offset {
    // Width and alignment are linear in arc length, but their product
    // generally isn't. Return both derivatives with respect to t.
    fn section_at(&self, t: f64, speed: f64) -> (Section, f64, f64) {
        if self.start == self.end {
            return (self.start, 0., 0.);
        }
        let section = match t {
            0. => self.start,
            1. => self.end,
            _ => {
                let s = self.segment.subsegment(0.0..t).arclen(ACCURACY * 0.1);
                self.start.lerp(self.end, s / self.length)
            }
        };
        let du = speed / self.length;
        let dw = du * (self.end.width - self.start.width);
        let da = du * (self.end.alignment - self.start.alignment);
        (section, dw, da)
    }

    fn sample(&self, t: f64) -> Sample {
        let seg = self.segment;
        let (velocity, acceleration) = match seg {
            PathSeg::Line(line) => (line.p1 - line.p0, Vec2::ZERO),
            _ => {
                let derivative = seg.to_cubic().deriv();
                (
                    derivative.eval(t).to_vec2(),
                    derivative.deriv().eval(t).to_vec2(),
                )
            }
        };
        let speed = velocity.hypot();
        let tangent = if speed == 0. {
            unit_tangent(seg, t).unwrap()
        } else {
            velocity / speed
        };
        let normal = tangent.turn_90();
        let center = seg.eval(t);

        let (section, dw, da) = self.section_at(t, speed);

        // For edge C + d N the derivative is C' + d N' + d' N. The
        // normal turns at the same rate as the tangent, towards -T.
        let d_normal = if speed > 0. {
            -tangent * (tangent.cross(acceleration) / speed)
        } else {
            Vec2::ZERO
        };
        let edges = [0., 1.].map(|side| {
            let alignment = section.alignment - side;
            let d = section.width * alignment;
            let dd = dw * alignment + section.width * da;
            (center + normal * d, velocity + d_normal * d + normal * dd)
        });
        Sample { t, edges }
    }

    /// Each side stops subdividing as soon as it fits. This matters when
    /// one offset is zero and the other follows a tight bend.
    fn fit(
        &self,
        [start, mid, end]: [Sample; 3],
        mut active: [bool; 2],
        depth: u8,
        edges: &mut [CubicBezier; 2],
    ) {
        let dt = end.t - start.t;
        let [quarter, three_quarters] = [0.25, 0.75].map(|u| self.sample(start.t + dt * u));
        for side in 0..2 {
            if !active[side] {
                continue;
            }
            let (p0, v0) = start.edges[side];
            let (p1, v1) = end.edges[side];
            // A cubic's endpoint derivative is three times its handle vector.
            let cubic = CubicBez::new(p0, p0 + v0 * (dt / 3.), p1 - v1 * (dt / 3.), p1);
            if depth < 16
                && [(0.5, &mid), (0.25, &quarter), (0.75, &three_quarters)]
                    .into_iter()
                    .any(|(u, probe)| cubic.eval(u).distance(probe.edges[side].0) > ACCURACY)
            {
                continue;
            }
            let segment = if cubic.p1.distance(p0.lerp(p1, 1. / 3.)) < ACCURACY * 0.1
                && cubic.p2.distance(p0.lerp(p1, 2. / 3.)) < ACCURACY * 0.1
            {
                CubicSegment::Line(p1)
            } else {
                CubicSegment::Curve(cubic.p1, cubic.p2, p1)
            };
            edges[side].segments.push(segment);
            active[side] = false;
        }
        if active[0] || active[1] {
            // The quarter points become the midpoints of the two halves.
            self.fit([start, quarter, mid], active, depth + 1, edges);
            self.fit([mid, three_quarters, end], active, depth + 1, edges);
        }
    }
}
