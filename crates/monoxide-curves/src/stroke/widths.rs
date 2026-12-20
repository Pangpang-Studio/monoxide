//! Resolve sparse width and alignment anchors at solved segment boundaries.

use std::collections::BTreeMap;

use itertools::Itertools;
use kurbo::{ParamCurveArclen, PathSeg};

use super::offset::ACCURACY;
use crate::{
    SpiroCurve,
    spiro::{default_alignment, default_width_factor},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Section {
    pub width: f64,
    pub alignment: f64,
}

impl Section {
    pub fn lerp(self, other: Self, t: f64) -> Self {
        Self {
            width: self.width + (other.width - self.width) * t,
            alignment: self.alignment + (other.alignment - self.alignment) * t,
        }
    }
}

/// A constant stroke needs neither arc lengths nor a table of sections.
pub(super) enum Profile {
    Uniform(Section),
    Varying {
        sections: Vec<Section>,
        lengths: Vec<f64>,
    },
}

impl Profile {
    pub fn spiro(
        curve: &SpiroCurve,
        width: f64,
        segments: &[PathSeg],
        bounds: &[usize],
        closed: bool,
    ) -> Self {
        let first =
            |map: &BTreeMap<usize, f64>, default| map.values().next().copied().unwrap_or(default);
        let initial = Section {
            width: width * first(&curve.width_factors, default_width_factor()),
            alignment: first(&curve.alignment, default_alignment()),
        };
        if curve.width_factors.values().all_equal() && curve.alignment.values().all_equal() {
            return Self::Uniform(initial);
        }

        let lengths = segments
            .iter()
            .map(|s| s.arclen(ACCURACY * 0.1))
            .collect_vec();
        // A Spiro span may contain multiple cubics. Interpolate directly at
        // their boundaries, including the endpoint of the last segment.
        let mut sections = vec![initial; segments.len() + 1];
        interpolate(&curve.width_factors, bounds, closed, &lengths, |i, v| {
            sections[i].width = width * v
        });
        interpolate(&curve.alignment, bounds, closed, &lengths, |i, v| {
            sections[i].alignment = v
        });
        if closed {
            sections[segments.len()] = sections[0];
        }
        Self::Varying { sections, lengths }
    }

    pub fn at(&self, i: usize) -> Section {
        match self {
            Self::Uniform(section) => *section,
            Self::Varying { sections, .. } => sections[i],
        }
    }
}

/// Open profiles hold the nearest anchor beyond either end. Closed profiles
/// interpolate from the last anchor back to the first across the seam.
fn interpolate(
    anchors: &BTreeMap<usize, f64>,
    bounds: &[usize],
    closed: bool,
    lengths: &[f64],
    mut set: impl FnMut(usize, f64),
) {
    if anchors.values().all_equal() {
        return;
    }
    let n = lengths.len();
    let (&first, &a) = anchors.first_key_value().unwrap();
    let (&last, &b) = anchors.last_key_value().unwrap();
    let wrap = closed.then_some((n + bounds[first], a));
    let anchors = anchors.iter().map(|(&k, &v)| (bounds[k], v));
    for ((start, a), (end, b)) in anchors.chain(wrap).tuple_windows() {
        let total: f64 = (start..end).map(|i| lengths[i % n]).sum();
        let mut distance = 0.;
        for i in start..end {
            let t = if total == 0. { 0. } else { distance / total };
            set(i % n, a + (b - a) * t);
            distance += lengths[i % n];
        }
    }
    if !closed {
        for i in bounds[last]..=n {
            set(i, b);
        }
    }
}

#[cfg(test)]
mod tests {
    use kurbo::Line;

    use super::*;

    #[test]
    fn sparse_anchors_use_the_distance_at_each_knot() {
        // The span from knot 1 to knot 2 contains two solved segments.
        let segments =
            [1., 2., 6., 3.].map(|length| PathSeg::Line(Line::new((0., 0.), (length, 0.))));
        let mut curve = SpiroCurve::default();
        curve.alignment.extend([(1, 0.25), (2, 1.25)]);
        let sample = |closed| {
            let profile = Profile::spiro(&curve, 1., &segments, &[0, 1, 3, 4], closed);
            [0, 1, 2, 3, 4].map(|i| profile.at(i).alignment)
        };
        assert_eq!(sample(false), [0.25, 0.25, 0.5, 1.25, 1.25]);
        assert_eq!(sample(true), [0.5, 0.25, 0.5, 1.25, 0.5]);
    }
}
