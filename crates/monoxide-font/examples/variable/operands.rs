//! Keep each filled operand of an authored union available for point matching
//! across masters. Affine transforms distribute over union. A stroke of a
//! union uses the merged perimeter and must be evaluated as a single operand.
use std::sync::Arc;

use anyhow::{Result, ensure};
use kurbo::BezPath;
use linesweeper::{BinaryOp, topology::Topology};
use monoxide_curves::CubicBezier;
use monoxide_script::{ast::OutlineExpr, eval::eval_outline};

pub(super) fn evaluate(expr: &Arc<OutlineExpr>) -> Result<Vec<Vec<CubicBezier>>> {
    let mut leaves = Vec::new();
    collect(expr, &mut leaves);
    let union = leaves.len() > 1;
    leaves
        .iter()
        .map(|leaf| {
            let mut contours = Vec::new();
            eval_outline(leaf, &mut contours, &mut ())?;
            if union {
                normalize(contours)
            } else {
                Ok(contours)
            }
        })
        .collect()
}

fn collect(expr: &Arc<OutlineExpr>, out: &mut Vec<Arc<OutlineExpr>>) {
    match expr.as_ref() {
        OutlineExpr::Bool(BinaryOp::Union, a, b) => {
            collect(a, out);
            collect(b, out);
        }
        OutlineExpr::Transformed(child, affine) => {
            let first = out.len();
            collect(child, out);
            for leaf in &mut out[first..] {
                *leaf = Arc::clone(leaf).transformed(*affine);
            }
        }
        _ => out.push(Arc::clone(expr)),
    }
}

fn normalize(contours: Vec<CubicBezier>) -> Result<Vec<CubicBezier>> {
    // Linesweeper's positive boundary is the reverse of the font's. Checking
    // the winding of whole regions preserves counters and fitted cubic handles.
    let path: BezPath = contours
        .iter()
        .flat_map(|c| c.to_kurbo().reverse_subpaths())
        .collect();
    ensure!(path.is_finite(), "non-finite union operand");
    let topology = Topology::from_path(&path, 1e-6)?;
    let mut positive = false;
    let mut negative = false;
    for segment in topology.segment_indices() {
        let half = segment.first_half();
        for &winding in [
            topology.winding_clockwise(half),
            topology.winding_counter_clockwise(half),
        ] {
            positive |= winding > 0;
            negative |= winding < 0;
        }
    }
    match (positive, negative) {
        (true, false) => Ok(contours),
        (false, true) => Ok(contours.iter().map(CubicBezier::reversed).collect()),
        (false, false) => Ok(Vec::new()),
        (true, true) => Ok(topology
            .contours(|w| *w != 0)
            .contours()
            .map(|c| CubicBezier::from_kurbo(&c.path.reverse_subpaths()))
            .collect()),
    }
}

#[cfg(test)]
mod tests;
