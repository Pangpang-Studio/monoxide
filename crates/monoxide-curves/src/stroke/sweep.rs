//! Resolve the ink swept by the stroke before its contours reach the glyph
//! evaluator.

use kurbo::{BezPath, PathEl, Point, Shape};
use linesweeper::topology::Topology;

use super::offset::OffsetProfile;
use crate::CubicBezier;

const ACCURACY: f64 = OffsetProfile::TOLERANCE;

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
pub(super) fn simple_span([left, right]: &[BezPath; 2]) -> bool {
    let start = |e: &BezPath| e.elements()[0].end_point().unwrap();
    let a = start(left).midpoint(start(right));
    let b = left
        .current_position()
        .unwrap()
        .midpoint(right.current_position().unwrap());
    let center = a.midpoint(b);
    let ordered = |edge: &BezPath, sign: f64| {
        let mut prev = a - center;
        let mut advance = |p: Point| {
            let v = p - center;
            let ok = sign * (b - a).cross(v) > 0. && sign * prev.cross(v) < 0.;
            prev = v;
            ok
        };
        edge.iter().all(|el| match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => advance(p),
            PathEl::CurveTo(a, b, c) => advance(a) && advance(b) && advance(c),
            _ => false,
        })
    };
    ordered(left, 1.) && ordered(right, -1.)
}

/// In font coordinates a swept span normally winds clockwise. When an offset
/// passes the center of curvature, part of the span winds the other way. Save
/// that ink before adjoining spans can cancel it and leave a false counter.
pub(super) fn collect_folded_ink(edges: &[BezPath; 2], ink: &mut BezPath) {
    // Left edge forward and right edge backward give ordinary ink negative
    // winding in font coordinates. A positive region here is a fold.
    let mut span = edges[0].clone();
    super::outline::close_open_stroke(&mut span, &edges[1]);
    let topology = Topology::from_path(&span, ACCURACY * 0.1).expect("span is closed");
    for region in topology.contours(|w| *w > 0).contours() {
        if resolved_area(&region.path) {
            ink.extend(region.path.iter());
        }
    }
}

pub(super) fn filled_contours(outlines: &[BezPath], folded_ink: &BezPath) -> Vec<CubicBezier> {
    // Linesweeper uses positive winding for the outer boundary.
    let path = outlines
        .iter()
        .flat_map(BezPath::reverse_subpaths)
        .collect();
    let contours = if folded_ink.is_empty() {
        let topology =
            Topology::from_path(&path, ACCURACY * 0.1).expect("stroke boundaries are closed");
        if topology.has_normal_contours(()) {
            // The input already bounds the desired fill. Rebuilding it can
            // perturb fitted control points enough to affect font rounding.
            return outlines.iter().map(CubicBezier::from_kurbo).collect();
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
