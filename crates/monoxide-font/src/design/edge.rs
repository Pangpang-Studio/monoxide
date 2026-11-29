//! Expressions for the fitted boundary controls. For centerline C, left unit
//! normal N and signed distance d, the edge is C + d N. Width and alignment
//! are independent functions of distance along the centerline.
use std::{
    collections::BTreeMap,
    ops::{Add, Mul, Sub},
    sync::Arc,
};

use monoxide_curves::{
    CubicBezier, CubicSegment,
    cube::CubicSegmentFull,
    stroke::{
        FittedSides,
        fit::{FitPoint, fit_edge},
        populate_with_interpolation,
    },
};
use sirop::SpiralScalar;

use super::{Point2D, Position, Scalar, SpiroBuilder, expr::Sample};

impl Add for Point2D {
    type Output = Self;

    fn add(self, b: Self) -> Self {
        Self::new(self.x + b.x, self.y + b.y)
    }
}
impl Sub for Point2D {
    type Output = Self;

    fn sub(self, b: Self) -> Self {
        Self::new(self.x - b.x, self.y - b.y)
    }
}
impl<T: Into<Scalar>> Mul<T> for Point2D {
    type Output = Self;

    fn mul(self, k: T) -> Self {
        let k = k.into();
        Self::new(self.x * k, self.y * k)
    }
}
impl Point2D {
    fn magnitude(self) -> Scalar {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    fn left_normal(self) -> Self {
        Self::new(-self.y, self.x)
    }

    fn cross(self, b: Self) -> Scalar {
        self.x * b.y - self.y * b.x
    }
}

impl FitPoint for Point2D {
    type Velocity = Self;

    fn displaced(self, derivative: Self, dt: f64) -> Self {
        self + derivative * dt
    }

    fn lerp(self, end: Self, t: f64) -> Self {
        self + (end - self) * t
    }

    fn cubic([a, b, c, d]: [Self; 4], t: f64) -> Self {
        let u = 1. - t;
        a * (u * u * u) + (b * (u * u * 3.) + (c * (u * 3.) + d * t) * t) * t
    }

    fn farther_than(self, other: Self, tolerance: f64) -> bool {
        Scalar::from(tolerance).lt((self - other).magnitude())
    }

    fn nearer_than(self, other: Self, tolerance: f64) -> bool {
        (self - other).magnitude().lt(tolerance.into())
    }
}

struct Jet {
    point: Point2D,
    velocity: Point2D,
    acceleration: Point2D,
}

enum Centerline {
    Line([Point2D; 2]),
    Cubic([Point2D; 4]),
}
impl Centerline {
    fn jet(&self, t: f64) -> Jet {
        match *self {
            Self::Line([a, b]) => Jet {
                point: a.lerp(b, t),
                velocity: b - a,
                acceleration: Point2D::default(),
            },
            Self::Cubic(controls @ [a, b, c, d]) => {
                let u = 1. - t;
                let v0 = (b - a) * 3.;
                let v1 = (c - b) * 3.;
                let v2 = (d - c) * 3.;
                Jet {
                    point: Point2D::cubic(controls, t),
                    velocity: v0 * (u * u) + (v1 * (u * 2.) + v2 * t) * t,
                    acceleration: ((v1 - v0) * 2.).lerp((v2 - v1) * 2., t),
                }
            }
        }
    }

    fn chord(&self) -> Point2D {
        match *self {
            Self::Line([a, b]) => b - a,
            Self::Cubic([a, _, _, d]) => d - a,
        }
    }
}

#[derive(Clone, Copy)]
struct Section {
    width: Scalar,
    alignment: Scalar,
}
impl Section {
    fn lerp(self, end: Self, u: Scalar) -> Self {
        Self {
            width: self.width + (end.width - self.width) * u,
            alignment: self.alignment + (end.alignment - self.alignment) * u,
        }
    }
}
struct EdgeSpan {
    path: Centerline,
    segment: Arc<CubicSegmentFull<Position>>,
    length: Scalar,
    from: Section,
    to: Section,
    constant: bool,
}

impl EdgeSpan {
    fn sample(&self, t: f64, side: f64) -> (Point2D, Point2D) {
        let section = if self.constant || t == 0. {
            self.from
        } else if t == 1. {
            self.to
        } else {
            let distance = Scalar::arc_length(&self.segment, t);
            self.from.lerp(self.to, distance / self.length)
        };
        let alignment = section.alignment - side;
        let distance = section.width * alignment;
        let Jet {
            point,
            velocity,
            acceleration,
        } = self.path.jet(t);
        let speed = velocity.magnitude();
        let moving = Scalar::ZERO.lt(speed);
        let tangent = if moving {
            velocity * (1. / speed)
        } else {
            let length = acceleration.magnitude();
            if Scalar::ZERO.lt(length) {
                let direction = if t == 1. { -1. } else { 1. };
                acceleration * (direction / length)
            } else {
                let chord = self.path.chord();
                chord * (1. / chord.magnitude())
            }
        };
        let normal = tangent.left_normal();
        let d_tangent = if moving {
            normal * (tangent.cross(acceleration) / speed)
        } else {
            Point2D::default()
        };
        let d_offset = (speed / self.length)
            * ((self.to.width - self.from.width) * alignment
                + section.width * (self.to.alignment - self.from.alignment));
        (
            point + normal * distance,
            velocity + d_tangent.left_normal() * distance + normal * d_offset,
        )
    }
}

pub(super) struct BoundaryEdges(Vec<FittedSides<Point2D>>);
impl BoundaryEdges {
    /// Markers are the first cubic at each authored knot, including the
    /// one-past-the-end marker for an open path.
    pub fn record(
        curve: &CubicBezier<Position>,
        width: Scalar,
        spiro: Option<(&SpiroBuilder, &[usize])>,
    ) -> Self {
        let segments: Vec<_> = curve.segment_iter().map(Arc::new).collect();
        let lengths: Vec<_> = segments.iter().map(|s| Scalar::arc_length(s, 1.)).collect();
        let markers: Vec<_> = spiro.map_or_else(
            || (0..=segments.len()).collect(),
            |(_, indices)| indices.to_vec(),
        );
        let span_lengths: Vec<Scalar> = markers
            .iter()
            .enumerate()
            .map(|(i, &start)| {
                let end = markers.get(i + 1).copied().unwrap_or(segments.len());
                lengths[start..end].iter().copied().sum()
            })
            .collect();
        let profile = |attribute: fn(&super::SpiroInst) -> Option<Scalar>, default: f64| {
            let anchors: BTreeMap<_, _> = spiro
                .into_iter()
                .flat_map(|(s, _)| s.knots.iter().enumerate())
                .filter_map(|(i, k)| attribute(k).map(|a| (i, a)))
                .collect();
            populate_with_interpolation(
                &anchors,
                Scalar::from(default),
                curve.closed,
                &span_lengths,
                Scalar::equal,
            )
        };
        let sections: Vec<_> = profile(|k| k.width, 1.)
            .into_iter()
            .zip(profile(|k| k.alignment, 0.5))
            .map(|(k, alignment)| Section {
                width: width * k,
                alignment,
            })
            .collect();
        let mut fits = Vec::with_capacity(segments.len());
        for (i, &start) in markers.iter().enumerate() {
            let end = markers.get(i + 1).copied().unwrap_or(segments.len());
            let mut distance = Scalar::ZERO;
            for j in start..end {
                if !Scalar::ZERO.lt(lengths[j]) {
                    fits.push([vec![], vec![]]);
                    continue;
                }
                let section_at = |distance| {
                    sections[i].lerp(
                        sections[(i + 1) % sections.len()],
                        distance / span_lengths[i],
                    )
                };
                let from = section_at(distance);
                distance += lengths[j];
                let to = section_at(distance);
                let segment = &segments[j];
                let a = segment.start.coords();
                let path = match segment.rest {
                    CubicSegment::Line(b) => Centerline::Line([a, b.coords()]),
                    CubicSegment::Curve(b, c, d) => {
                        Centerline::Cubic([a, b.coords(), c.coords(), d.coords()])
                    }
                };
                let edge = EdgeSpan {
                    path,
                    segment: Arc::clone(segment),
                    length: lengths[j],
                    from,
                    to,
                    constant: from.width.equal(to.width) && from.alignment.equal(to.alignment),
                };
                fits.push([0., 1.].map(|side| {
                    let mut out = vec![];
                    fit_edge(|t| edge.sample(t, side), &mut out);
                    out
                }));
            }
        }
        Self(fits)
    }

    pub fn at(&self, values: &[Sample]) -> Vec<FittedSides> {
        self.0
            .iter()
            .map(|sides| {
                sides.each_ref().map(|side| {
                    side.iter()
                        .map(|s| {
                            let point = |p| Position::from(p).at(values);
                            match *s {
                                CubicSegment::Line(p) => CubicSegment::Line(point(p)),
                                CubicSegment::Curve(p, q, r) => {
                                    CubicSegment::Curve(point(p), point(q), point(r))
                                }
                            }
                        })
                        .collect()
                })
            })
            .collect()
    }
}
