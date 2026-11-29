//! Follow the solver decisions of one design location while retaining the
//! expressions for the emitted controls. A different decision invalidates
//! this trace before its geometry is returned.
use std::sync::Arc;

use monoxide_curves::{
    CubicBezier, CubicSegment,
    error::Error,
    stroke::{stroke_bezier_with_edges, stroke_solved_spiro},
};
use monoxide_script::{
    ast,
    dsl::{self, IntoOutlineExt},
};
use sirop::bez::Ctx;

use super::{
    Position, Scalar,
    edge::BoundaryEdges,
    expr::{Program, Sample},
    outline::*,
};
use crate::FontParamSettings;

/// Expressions for a glyph's solved centerlines and fitted stroke controls,
/// together with the comparisons that specialize them to a master.
pub struct GlyphTrace {
    pub(super) program: Program,
    pub(super) outlines: Vec<TracedOutline>,
}

impl GlyphTrace {
    /// Replay the master calculation. `None` means that a solver decision
    /// changed and the caller must trace the new location.
    pub fn instantiate(&self, settings: FontParamSettings) -> Result<Option<ast::Glyph>, Error> {
        let Some(values) = self.program.evaluate(settings.values()) else {
            return Ok(None);
        };
        let outlines = self
            .outlines
            .iter()
            .map(|outline| outline.at(&values))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(ast::Glyph::builder().outlines(outlines).build()))
    }
}

struct SolvedPath {
    curve: CubicBezier<Position>,
    knots: Vec<usize>,
}

impl Ctx<Scalar> for SolvedPath {
    fn move_to(&mut self, to: (Scalar, Scalar)) {
        self.curve.start = to.into();
    }

    fn line_to(&mut self, to: (Scalar, Scalar)) {
        self.curve.segments.push(CubicSegment::Line(to.into()));
    }

    fn cubic_to(&mut self, c1: (Scalar, Scalar), c2: (Scalar, Scalar), end: (Scalar, Scalar)) {
        self.curve
            .segments
            .push(CubicSegment::Curve(c1.into(), c2.into(), end.into()));
    }

    fn mark_knot(&mut self, _: usize) {
        self.knots.push(self.curve.segments.len());
    }
}

fn solve(spiro: &SpiroBuilder) -> Result<SolvedPath, sirop::Error> {
    let cps = spiro.knots.iter().map(|k| {
        let p = k.point.coords();
        sirop::Cp {
            pt: (p.x, p.y),
            ty: k.kind.into(),
        }
    });
    let mut path = SolvedPath {
        curve: CubicBezier {
            start: (0., 0.).into(),
            segments: vec![],
            closed: spiro.closed,
        },
        knots: vec![],
    };
    sirop::bezier_with(cps, &mut path, spiro.closed, None)?;
    if !spiro.closed {
        path.knots.push(path.curve.segments.len());
    }
    Ok(path)
}

fn authored_bezier(b: &BezierBuilder) -> CubicBezier<Position> {
    CubicBezier {
        start: b.start,
        closed: false,
        segments: b
            .insts
            .iter()
            .map(|i| match *i {
                BezierInst::Line(p) => CubicSegment::Line(p),
                BezierInst::Curve(p, q, r) => CubicSegment::Curve(p, q, r),
            })
            .collect(),
    }
}

pub(super) fn evaluate_curve(curve: &CubicBezier<Position>, v: &[Sample]) -> CubicBezier {
    CubicBezier {
        start: curve.start.at(v),
        closed: curve.closed,
        segments: curve
            .segments
            .iter()
            .map(|s| match *s {
                CubicSegment::Line(p) => CubicSegment::Line(p.at(v)),
                CubicSegment::Curve(p, q, r) => CubicSegment::Curve(p.at(v), q.at(v), r.at(v)),
            })
            .collect(),
    }
}

pub(super) enum TracedOutline {
    Curve(CubicBezier<Position>),
    BezierStroke {
        curve: CubicBezier<Position>,
        width: Scalar,
        edges: BoundaryEdges,
    },
    SpiroStroke {
        edges: BoundaryEdges,
        curve: CubicBezier<Position>,
        markers: Vec<usize>,
        source: SpiroBuilder,
        width: Scalar,
    },
    Stroked(Box<Self>, Scalar),
    Transformed(Box<Self>, Affine2D),
    Union(Box<Self>, Box<Self>),
}

impl TracedOutline {
    pub(super) fn record(source: &OutlineExpr) -> Result<Self, sirop::Error> {
        Ok(match source {
            OutlineExpr::Spiro(spiro) => Self::Curve(solve(spiro)?.curve),
            OutlineExpr::Bezier(bezier) => Self::Curve(authored_bezier(bezier)),
            OutlineExpr::Stroked(child, width) => match child.as_ref() {
                OutlineExpr::Spiro(spiro) => {
                    let SolvedPath { curve, knots } = solve(spiro)?;
                    let edges = BoundaryEdges::record(&curve, *width, Some((spiro, &knots)));
                    Self::SpiroStroke {
                        edges,
                        curve,
                        markers: knots,
                        source: spiro.clone(),
                        width: *width,
                    }
                }
                OutlineExpr::Bezier(b) => {
                    let curve = authored_bezier(b);
                    let edges = BoundaryEdges::record(&curve, *width, None);
                    Self::BezierStroke {
                        curve,
                        width: *width,
                        edges,
                    }
                }
                _ => Self::Stroked(Box::new(Self::record(child)?), *width),
            },
            OutlineExpr::Transformed(child, t) => {
                Self::Transformed(Box::new(Self::record(child)?), t.clone())
            }
            OutlineExpr::Union(a, b) => {
                Self::Union(Box::new(Self::record(a)?), Box::new(Self::record(b)?))
            }
        })
    }

    fn at(&self, v: &[Sample]) -> Result<Arc<ast::OutlineExpr>, Error> {
        Ok(match self {
            Self::Curve(curve) => Arc::new(ast::OutlineExpr::Bezier(evaluate_curve(curve, v))),
            Self::BezierStroke {
                curve,
                width,
                edges,
            } => {
                let contours = stroke_bezier_with_edges(
                    &evaluate_curve(curve, v),
                    width.at(v),
                    &edges.at(v),
                    &mut (),
                )?;
                Arc::new(ast::OutlineExpr::Contours(contours))
            }
            Self::SpiroStroke {
                edges,
                curve,
                markers,
                source,
                width,
            } => {
                let builder = if source.closed {
                    dsl::SpiroBuilder::closed()
                } else {
                    dsl::SpiroBuilder::open()
                };
                let ast::OutlineExpr::Spiro(profile) =
                    builder.insts(source.knots.iter().map(|k| k.at(v))).build()
                else {
                    unreachable!()
                };
                let contours = stroke_solved_spiro(
                    &profile,
                    width.at(v),
                    &evaluate_curve(curve, v),
                    markers,
                    Some(&edges.at(v)),
                    &mut (),
                )?;
                Arc::new(ast::OutlineExpr::Contours(contours))
            }
            Self::Stroked(child, width) => child.at(v)?.stroked(width.at(v)),
            Self::Transformed(child, t) => child.at(v)?.transformed(t.at(v)),
            Self::Union(a, b) => a.at(v)?.or(b.at(v)?),
        })
    }
}
