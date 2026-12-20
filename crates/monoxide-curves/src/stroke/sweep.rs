//! Resolve the ink swept by the stroke before its contours reach the glyph
//! evaluator.

use kurbo::{BezPath, Shape};
use linesweeper::topology::Topology;

use super::offset::ACCURACY;
use crate::CubicBezier;

// Coincident section lines can leave hairline seams in either topology pass.
// Compare area to perimeter so a long, thin sliver is measured across its
// width.
fn resolved_area(path: &BezPath) -> bool {
    path.area().abs() > ACCURACY * 0.1 * path.perimeter(ACCURACY).max(ACCURACY)
}

/// A sufficient test for a simple clockwise span. The chord between cap
/// midpoints separates the two edges. Within each half-plane, check that
/// the control points advance around the chord midpoint in angular order.
/// Bézier subdivision preserves that order, so neither edge can double
/// back across itself or a cap. Leave ambiguous cases to Linesweeper.
pub(super) fn simple_span([left, right]: &[CubicBezier; 2]) -> bool {
    let a = left.start.midpoint(right.start);
    let b = left.end().midpoint(right.end());
    let center = a.midpoint(b);
    let ordered = |edge: &CubicBezier, sign: f64| {
        let mut prev = a - center;
        for (_, p) in edge.iter() {
            let v = p - center;
            if sign * (b - a).cross(v) <= 0. || sign * prev.cross(v) >= 0. {
                return false;
            }
            prev = v;
        }
        true
    };
    ordered(left, 1.) && ordered(right, -1.)
}

/// In font coordinates a swept span normally winds clockwise. When an offset
/// passes the center of curvature, part of the span winds the other way. Save
/// that ink before adjoining spans can cancel it and leave a false counter.
pub(super) fn collect_folded_ink(edges: &[CubicBezier; 2], ink: &mut BezPath) {
    // Left edge forward and right edge backward give ordinary ink negative
    // winding in font coordinates. A positive region here is a fold.
    let mut span = edges[0].to_kurbo();
    let right = edges[1].reversed();
    span.line_to(right.start);
    span.extend(right.to_kurbo().iter().skip(1));
    span.close_path();
    let topology = Topology::from_path(&span, ACCURACY * 0.1).expect("span is closed");
    for region in topology.contours(|w| *w > 0).contours() {
        if resolved_area(&region.path) {
            ink.extend(region.path.iter());
        }
    }
}

pub(super) fn filled_contours(
    outlines: Vec<CubicBezier>,
    folded_ink: &BezPath,
) -> Vec<CubicBezier> {
    // Linesweeper uses positive winding for the outer boundary.
    let path = outlines
        .iter()
        .flat_map(|c| c.to_kurbo().reverse_subpaths())
        .collect();
    let contours = if folded_ink.is_empty() {
        let topology =
            Topology::from_path(&path, ACCURACY * 0.1).expect("stroke boundaries are closed");
        if topology.has_normal_contours(()) {
            // The input already bounds the desired fill. Rebuilding it can
            // perturb fitted control points enough to affect font rounding.
            return outlines;
        }
        topology.contours(|w| *w > 0)
    } else {
        // For a centered stroke wider than a circle's diameter, the inner
        // edge sweeps across the center. Opposite windings sum to zero there
        // even though the stroke covered it. A tracks the assembled outline
        // and B the folded ink saved per span. A region is filled if either
        // sign survives in A or B records coverage there.
        Topology::from_paths_binary(&path, folded_ink, ACCURACY * 0.1)
            .expect("stroke boundaries are closed")
            .contours(|w| w.shape_a != 0 || w.shape_b > 0)
    };
    contours
        .contours()
        .filter(|c| folded_ink.is_empty() || resolved_area(&c.path))
        .map(|c| CubicBezier::from_kurbo(&c.path.reverse_subpaths()))
        .collect()
}
