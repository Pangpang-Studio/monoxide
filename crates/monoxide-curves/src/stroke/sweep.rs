//! Resolve the ink swept by the stroke before its contours reach the glyph
//! evaluator.

use kurbo::{BezPath, Shape};
use linesweeper::topology::Topology;

use super::offset::ACCURACY;
use crate::CubicBezier;

/// In font coordinates a swept span normally winds clockwise. When an offset
/// passes the center of curvature, part of the span winds the other way. Save
/// that ink before adjoining spans can cancel it and leave a false counter.
pub(super) fn collect_folded_ink(edges: &[CubicBezier; 2], ink: &mut BezPath) {
    let mut span = edges[0].to_kurbo();
    let right = edges[1].reversed();
    span.line_to(right.start);
    span.extend(right.to_kurbo().iter().skip(1));
    span.close_path();
    let topology = Topology::from_path(&span, ACCURACY * 0.1).expect("span is closed");
    for region in topology.contours(|w| *w > 0).contours() {
        ink.extend(region.path.iter());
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
            return outlines;
        }
        topology.contours(|w| *w > 0)
    } else {
        // Either sign covers ink. A zero sum can also cover ink when a folded
        // span and a forward span traverse the same region in opposite senses.
        Topology::from_paths_binary(&path, folded_ink, ACCURACY * 0.1)
            .expect("stroke boundaries are closed")
            .contours(|w| w.shape_a != 0 || w.shape_b > 0)
    };
    contours
        .contours()
        // Coincident section lines can leave hairline seams after the union.
        // Discard seams thinner than the tolerance used for intersections.
        .filter(|c| {
            folded_ink.is_empty()
                || c.path.area().abs() > ACCURACY * 0.1 * c.path.perimeter(ACCURACY).max(ACCURACY)
        })
        .map(|c| CubicBezier::from_kurbo(&c.path.reverse_subpaths()))
        .collect()
}
