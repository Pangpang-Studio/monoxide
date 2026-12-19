//! Represents a spiro curve with additional attributes.

use std::collections::BTreeMap;

use monoxide_spiro::{SpiroCp, SpiroCpTy};

use crate::point::Point2D;

/// Represents a curve made of Spiro control points.
///
/// The type can be used to represent a curve that will later be stroked, or
/// just a raw spiro curve. In the latter case, the additional attributes
/// (tangent and stroke) are not used.
#[derive(Debug, Clone, Default)]
pub struct SpiroCurve {
    /// The control points of the curve.
    ///
    /// Not every control point is a knot of the curve: an
    /// [`SpiroCpTy::Anchor`] and its [`SpiroCpTy::Handle`] make a single knot.
    /// See [`Self::knots`].
    pub points: Vec<SpiroCp>,

    /// The overridden tangents at each knot. This overrides both the in and
    /// out tangents at the point. (It makes no sense overriding only one, since
    /// that would make an angled corner with at least one edge with the wrong
    /// stroke width, which is almost always undesirable.)
    pub tangents: BTreeMap<usize, Point2D>,

    /// The factor by which the width of the stroke is multiplied, at each knot.
    /// If not provided, interpolates between surrounding points.
    ///
    /// If no points to interpolate, the value is the same as 1.0.
    pub width_factors: BTreeMap<usize, f64>,

    /// The alignment of the stroke at each knot.
    /// If not provided, interpolates between surrounding points.
    /// If no points to interpolate, the value is the same as 0.5.
    ///
    /// # Value interpretation
    ///
    /// At the tangent at this point, the distance between the control point
    /// and the left edge of the stroke is `strokewidth * self.0`. This value
    /// it not limited to `0 <= x <= 1`, so that the stroke can be placed
    /// outside the curve if needed.
    ///
    /// Quick lookup:
    /// - Align the stroke to the right of the point -> 0
    /// - Middle aligned -> 0.5
    /// - Aligned the stroke to the left of the point -> 1
    ///
    /// ```plaintext
    /// | <- Stroke left edge
    /// |     ^ <- The curve being stroked, and its direction
    /// |     .        | <- Stroke right edge
    /// |     .        |
    /// *-----*--------*
    /// |     .        |
    /// |--x--|        |
    /// |-----w--------|
    ///
    /// self.0 = x / w
    /// ```
    pub alignment: BTreeMap<usize, f64>,
}

impl SpiroCurve {
    pub fn from_points(points: Vec<SpiroCp>, _is_closed: bool) -> Self {
        Self {
            points,
            ..Default::default()
        }
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// The knots of the curve, i.e. the control points where the stroke
    /// attributes of this curve apply.
    ///
    /// This is every control point except for the ones that only give the
    /// tangent of a preceding [`SpiroCpTy::Anchor`]: its [`SpiroCpTy::Handle`],
    /// or the [`SpiroCpTy::EndOpen`] that replaces it at the end of an open
    /// curve.
    pub fn knots(&self) -> impl Iterator<Item = &SpiroCp> {
        let prev = std::iter::once(None).chain(self.points.iter().map(Some));
        self.points
            .iter()
            .zip(prev)
            .filter_map(|(cp, prev)| match (prev, cp.ty) {
                (_, SpiroCpTy::Handle) => None,
                (Some(prev), SpiroCpTy::EndOpen) if prev.ty == SpiroCpTy::Anchor => None,
                (_, _) => Some(cp),
            })
    }

    /// The number of [`Self::knots`] in the curve.
    pub fn knot_count(&self) -> usize {
        self.knots().count()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl From<Vec<SpiroCp>> for SpiroCurve {
    fn from(points: Vec<SpiroCp>) -> Self {
        Self {
            points,
            ..Default::default()
        }
    }
}

pub fn default_width_factor() -> f64 {
    1.0
}

pub fn default_alignment() -> f64 {
    0.5
}
