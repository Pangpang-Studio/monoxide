use itertools::Itertools;
use linesweeper::{BinaryOp, FillRule, binary_op};
use monoxide_curves::{CubicBezier, SpiroCurve, convert::spiro_to_cube, xform::AffineExt};

use crate::{ast::OutlineExpr, trace::EvalTracer};

pub type EvalResult<E, A = EvalValue<<E as EvalTracer>::Id>> =
    Result<A, EvalError<<E as EvalTracer>::Id>>;

pub fn eval_outline<E: EvalTracer>(
    expr: &OutlineExpr,
    out: &mut Vec<CubicBezier>,
    dbg: &mut E,
) -> EvalResult<E, E::Id> {
    let (id, curves) = eval_outline_internal(expr, dbg)?.force_bezier(dbg)?;
    out.extend(curves);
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
                if E::needs_evaluate_intermediate() {
                    dbg.intermediate_output(self.id, &beziers);
                }
                dbg.intermediate_output(id, &beziers);
                (id, beziers)
            }
        })
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum EvalError<Id> {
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
            Ok(EvalValue::spiro(spiro.clone(), id))
        }
        OutlineExpr::Bool(op, lhs, rhs) => {
            let lhs = eval_outline_internal(lhs, dbg)?.force_bezier(dbg)?;
            let rhs = eval_outline_internal(rhs, dbg)?.force_bezier(dbg)?;
            eval_bool(*op, lhs, rhs, dbg)
        }
        OutlineExpr::Stroked(expr, width) => {
            let evaled = eval_outline_internal(expr, dbg)?;
            eval_stroked(evaled, *width, dbg)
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

fn eval_stroked<E: EvalTracer>(evaled: EvalValue<E::Id>, width: f64, dbg: &mut E) -> EvalResult<E> {
    let id = dbg.preallocate_next();
    let mut out = Vec::new();
    let mut centers = Vec::new();
    match evaled.kind {
        EvalValueKind::Spiros(curves) => {
            for curve in curves {
                let (center, contours) = curve
                    .stroke_with_centerline(width, &mut dbg.curve_debugger(id))
                    .map_err(|e| EvalError::CurveError(id, e))?;
                if E::needs_evaluate_intermediate() {
                    centers.push(center);
                }
                out.extend(contours);
            }
            if E::needs_evaluate_intermediate() {
                dbg.intermediate_output(evaled.id, &centers);
            }
        }
        EvalValueKind::Beziers(curves) => {
            for curve in &curves {
                out.extend(curve.stroke_to_cubic(width, &mut dbg.curve_debugger(id)));
            }
            centers = curves;
        }
    }
    let id = dbg.stroked(evaled.id, width, &out);
    if E::needs_evaluate_intermediate() {
        centers.extend_from_slice(&out);
        dbg.intermediate_output(id, &centers);
    }
    Ok(EvalValue {
        kind: EvalValueKind::Beziers(out),
        id,
    })
}
