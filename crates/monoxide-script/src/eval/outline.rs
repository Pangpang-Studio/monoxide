use itertools::Itertools;
use linesweeper::{BinaryOp, FillRule, binary_op};
use monoxide_curves::{
    CubicBezier, SpiroCurve, convert::spiro_to_cube, stroke::stroke_spiro_to_cubic,
    xform::AffineExt,
};

use crate::{ast::OutlineExpr, trace::EvalTracer};

pub type EvalResult<E, A = EvalValue<<E as EvalTracer>::Id>> =
    Result<A, EvalError<<E as EvalTracer>::Id>>;

pub fn eval_outline<E: EvalTracer>(
    expr: &OutlineExpr,
    out: &mut Vec<CubicBezier>,
    dbg: &mut E,
) -> EvalResult<E, E::Id> {
    let evaled = eval_outline_internal(expr, dbg)?;
    let id = match evaled.kind {
        EvalValueKind::Beziers(beziers) => {
            out.extend(beziers);
            evaled.id
        }
        EvalValueKind::Spiros(spiros) => {
            let output_size_before = out.len();
            let id = dbg.spiro_to_bezier(evaled.id);
            for spiro in spiros {
                let bez = spiro_to_cube(&spiro.points).map_err(|e| EvalError::CurveError(id, e))?;
                out.extend(bez);
            }
            dbg.intermediate_output(id, &out[output_size_before..]);
            id
        }
    };

    Ok(id)
}

/// Represents an intermediate value during the evaluation of a glyph.
#[derive(Debug, Clone)]
pub enum EvalValueKind {
    Beziers(Vec<CubicBezier>),
    Spiros(Vec<SpiroCurve>),
}

#[derive(Debug, Clone)]
pub struct EvalValue<Id> {
    pub kind: EvalValueKind,
    pub id: Id,
}

impl<Id: Copy> EvalValue<Id> {
    pub fn bezier(bezier: CubicBezier, id: Id) -> Self {
        Self {
            kind: EvalValueKind::Beziers(vec![bezier]),
            id,
        }
    }

    pub fn spiro(spiro: SpiroCurve, id: Id) -> Self {
        Self {
            kind: EvalValueKind::Spiros(vec![spiro]),
            id,
        }
    }

    pub fn force_bezier<E>(self, dbg: &mut E) -> EvalResult<E, (E::Id, Vec<CubicBezier>)>
    where
        E: EvalTracer<Id = Id>,
    {
        Ok(match self.kind {
            EvalValueKind::Beziers(beziers) => (self.id, beziers),
            EvalValueKind::Spiros(spiros) => {
                let mut beziers = vec![];
                let id = dbg.spiro_to_bezier(self.id);
                for spiro in &spiros {
                    let bez =
                        spiro_to_cube(&spiro.points).map_err(|e| EvalError::CurveError(id, e))?;
                    beziers.extend(bez);
                }
                dbg.intermediate_output(id, &beziers);
                (id, beziers)
            }
        })
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum EvalError<Id> {
    #[error(
        "bezier stroking unimplemented at {0}: try putting `.transformed()` before `.stroked()`"
    )]
    StrokingABezier(Id),

    #[error("boolean operation error at {0}: {1}")]
    Boolean(Id, #[source] linesweeper::Error),

    #[error("curve evaluation error at {0}: {1}")]
    CurveError(Id, #[source] monoxide_curves::error::Error),
}

fn eval_outline_internal<E: EvalTracer>(expr: &OutlineExpr, dbg: &mut E) -> EvalResult<E> {
    match expr {
        OutlineExpr::Bezier(cubic_bezier) => {
            let id = dbg.constructed_bezier(cubic_bezier);
            Ok(EvalValue::bezier(cubic_bezier.clone(), id))
        }
        OutlineExpr::Spiro(spiro) => {
            let id = dbg.constructed_spiro(&spiro.points);
            // convert to beziers if needed
            eval_to_bez(id, spiro, dbg)?;
            Ok(EvalValue::spiro(spiro.clone(), id))
        }
        OutlineExpr::Bool(op, lhs, rhs) => {
            let mut eval_half = |outline| {
                let evaled = eval_outline_internal(outline, dbg)?;
                let bez = match evaled.kind {
                    EvalValueKind::Beziers(bez) => bez,
                    EvalValueKind::Spiros(spiro) => spiro
                        .into_iter()
                        .map(|s| eval_to_bez(evaled.id, &s, dbg))
                        .flatten_ok()
                        .try_collect()?,
                };
                Ok((evaled.id, bez))
            };
            eval_bool(*op, eval_half(lhs)?, eval_half(rhs)?, dbg)
        }
        OutlineExpr::Stroked(outline_expr, width) => {
            let evaled = eval_outline_internal(outline_expr, dbg)?;
            match evaled.kind {
                EvalValueKind::Beziers(_) => Err(EvalError::StrokingABezier(evaled.id)),
                EvalValueKind::Spiros(eval_spiros) => {
                    eval_stroked(evaled.id, &eval_spiros, *width, dbg)
                }
            }
        }
        OutlineExpr::Transformed(expr, xform) => {
            let evaled = eval_outline_internal(expr, dbg)?;
            let (id, bezier) = evaled.force_bezier(dbg)?;
            let flips = xform.flips_direction();
            let xformed = bezier
                .iter()
                .map(|x| {
                    let xformed = x.xform(*xform);
                    if flips { xformed.reversed() } else { xformed }
                })
                .collect_vec();

            let id = dbg.transformed(id, xform, &xformed);
            dbg.intermediate_output(id, &xformed);
            Ok(EvalValue {
                id,
                kind: EvalValueKind::Beziers(xformed),
            })
        }
    }
}

fn eval_to_bez<E: EvalTracer>(
    id: E::Id,
    spiro: &SpiroCurve,
    dbg: &mut E,
) -> EvalResult<E, Vec<CubicBezier>> {
    let bez = spiro_to_cube(&spiro.points).map_err(|e| EvalError::CurveError(id, e))?;
    if E::needs_evaluate_intermediate() {
        dbg.intermediate_output(id, &bez);
    }
    Ok(bez)
}

fn eval_bool<E: EvalTracer>(
    op: BinaryOp,
    (lhs_id, lhs): (E::Id, Vec<CubicBezier>),
    (rhs_id, rhs): (E::Id, Vec<CubicBezier>),
    dbg: &mut E,
) -> EvalResult<E> {
    let id = dbg.boolean(op.into(), &[lhs_id, rhs_id]);
    let to_path = |contours: &[_]| contours.iter().flat_map(CubicBezier::to_kurbo).collect();
    let merged = binary_op(&to_path(&lhs), &to_path(&rhs), FillRule::NonZero, op)
        .map_err(|e| EvalError::Boolean(id, e))?
        .contours()
        // NOTE: We reverse the subpaths to avoid stacked beziers cancelling out each other.
        .map(|it| CubicBezier::from_kurbo(&it.path.reverse_subpaths()))
        .collect_vec();
    dbg.intermediate_output(id, &merged);
    Ok(EvalValue {
        kind: EvalValueKind::Beziers(merged),
        id,
    })
}

/// Removes the loops that stroking leaves at inner corners and tight bends, by
/// taking the union of the outline with itself.
fn remove_self_overlaps(contours: &[CubicBezier]) -> Result<Vec<CubicBezier>, linesweeper::Error> {
    let to_path = |contours: &[_]| contours.iter().flat_map(CubicBezier::to_kurbo).collect();
    let merged = binary_op(
        &to_path(contours),
        &to_path(&[]),
        FillRule::NonZero,
        BinaryOp::Union,
    )?;
    Ok(merged
        .contours()
        // NOTE: Same as in `eval_bool`, we reverse the subpaths to avoid
        // stacked beziers cancelling out each other.
        .map(|it| CubicBezier::from_kurbo(&it.path.reverse_subpaths()))
        .collect())
}

fn eval_stroked<E: EvalTracer>(
    evaled_id: E::Id,
    eval_spiros: &[SpiroCurve],
    width: f64,
    dbg: &mut E,
) -> EvalResult<E> {
    // For each of the spiro curves, stroke them. This may result in
    // more than one contour per original spiro.
    let id = dbg.preallocate_next();

    let mut out_beziers: Vec<CubicBezier> = vec![];
    for spiro in eval_spiros {
        let contours = stroke_spiro_to_cubic(spiro, width, &mut dbg.curve_debugger(id))
            .map_err(|e| EvalError::CurveError(id, e))?;
        out_beziers.extend(remove_self_overlaps(&contours).map_err(|e| EvalError::Boolean(id, e))?);
    }

    let id = dbg.stroked(evaled_id, width, &out_beziers);

    if E::needs_evaluate_intermediate() {
        // Show both the original spiro and the stroked outline
        let bezs: Vec<_> = eval_spiros
            .iter()
            .map(|spiro| spiro_to_cube(&spiro.points).map_err(|e| EvalError::CurveError(id, e)))
            .flatten_ok()
            .chain(out_beziers.iter().cloned().map(Ok))
            .try_collect()?;
        dbg.intermediate_output(id, &bezs);
    }

    Ok(EvalValue {
        kind: EvalValueKind::Beziers(out_beziers),
        id, // Use the ID from dbg.stroked
    })
}
