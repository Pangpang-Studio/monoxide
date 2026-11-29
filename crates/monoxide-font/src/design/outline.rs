//! Recipes keep authored points, stroke attributes, and transforms symbolic.
//! Instantiation hands concrete instructions back to the normal geometry DSL.
use std::sync::Arc;

use kurbo::Affine;
use monoxide_script::{ast, dsl as numeric};
use monoxide_spiro::SpiroCpTy;

use super::expr::{Point2D, Position, Sample, Scalar, Vector};

#[derive(Clone, Debug)]
pub(crate) enum Affine2D {
    Translate(Vector),
    Reflect(Position, Vector),
    Rotate(f64, Position),
    Product(Arc<Self>, Arc<Self>),
}
impl Affine2D {
    pub fn translate(d: impl Into<Vector>) -> Self {
        Self::Translate(d.into())
    }

    pub fn reflect(p: impl Into<Position>, d: impl Into<Vector>) -> Self {
        Self::Reflect(p.into(), d.into())
    }

    pub fn rotate_about(angle: f64, p: impl Into<Position>) -> Self {
        Self::Rotate(angle, p.into())
    }

    pub fn pre_reflect(self, p: impl Into<Position>, d: impl Into<Vector>) -> Self {
        Self::Product(Arc::new(self), Arc::new(Self::reflect(p, d)))
    }

    pub fn then_reflect(self, p: impl Into<Position>, d: impl Into<Vector>) -> Self {
        Self::Product(Arc::new(Self::reflect(p, d)), Arc::new(self))
    }

    pub(super) fn at(&self, v: &[Sample]) -> Affine {
        match self {
            Self::Translate(d) => Affine::translate(d.at(v)),
            Self::Reflect(p, d) => Affine::reflect(p.at(v), d.at(v)),
            Self::Rotate(a, p) => Affine::rotate_about(*a, p.at(v)),
            Self::Product(a, b) => a.at(v) * b.at(v),
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct SpiroInst {
    pub(super) kind: SpiroCpTy,
    pub(super) point: Position,
    pub(super) heading: Option<Point2D>,
    pub(super) alignment: Option<Scalar>,
    pub(super) width: Option<Scalar>,
}
impl SpiroInst {
    pub fn new(kind: SpiroCpTy, p: impl Into<Position>) -> Self {
        Self {
            kind,
            point: p.into(),
            heading: None,
            alignment: None,
            width: None,
        }
    }

    pub fn heading(mut self, p: impl Into<Point2D>) -> Self {
        self.heading = Some(p.into());
        self
    }

    pub fn aligned(mut self, a: impl Into<Scalar>) -> Self {
        self.alignment = Some(a.into());
        self
    }

    pub fn width(mut self, w: impl Into<Scalar>) -> Self {
        self.width = Some(w.into());
        self
    }

    pub(super) fn at(&self, v: &[Sample]) -> numeric::SpiroInst {
        let mut inst = numeric::SpiroInst::from(self.kind.at(self.point.at(v)));
        if let Some(p) = self.heading {
            inst = inst.heading(Position::from(p).at(v));
        }
        if let Some(w) = self.width {
            inst = inst.width(w.at(v));
        }
        if let Some(a) = self.alignment {
            inst = inst.aligned(a.at(v));
        }
        inst
    }
}
#[derive(Debug, Clone)]
pub(crate) struct SpiroBuilder {
    pub(super) closed: bool,
    pub(super) knots: Vec<SpiroInst>,
}
impl SpiroBuilder {
    pub fn open() -> Self {
        Self {
            closed: false,
            knots: Vec::new(),
        }
    }

    pub fn closed() -> Self {
        Self {
            closed: true,
            knots: Vec::new(),
        }
    }

    pub fn insts(mut self, iter: impl IntoIterator<Item = SpiroInst>) -> Self {
        self.knots.extend(iter);
        self
    }
}
#[derive(Debug, Clone)]
pub(crate) enum BezierInst {
    Line(Position),
    Curve(Position, Position, Position),
}
#[derive(Debug, Clone)]
pub(crate) struct BezierBuilder {
    pub(super) start: Position,
    pub(super) insts: Vec<BezierInst>,
}
impl BezierBuilder {
    pub fn open(p: impl Into<Position>) -> Self {
        Self {
            start: p.into(),
            insts: vec![],
        }
    }

    pub fn insts(mut self, iter: impl IntoIterator<Item = BezierInst>) -> Self {
        self.insts.extend(iter);
        self
    }
}

#[derive(Debug, Clone)]
pub(crate) enum OutlineExpr {
    Spiro(SpiroBuilder),
    Bezier(BezierBuilder),
    Stroked(Arc<Self>, Scalar),
    Transformed(Arc<Self>, Affine2D),
    Union(Arc<Self>, Arc<Self>),
}
impl OutlineExpr {
    fn at(&self, v: &[Sample]) -> Arc<ast::OutlineExpr> {
        use numeric::{IntoOutline as _, IntoOutlineExt as _};
        match self {
            Self::Spiro(s) => {
                let builder = if s.closed {
                    numeric::SpiroBuilder::closed()
                } else {
                    numeric::SpiroBuilder::open()
                };
                builder
                    .insts(s.knots.iter().map(|k| k.at(v)))
                    .into_outline()
            }
            Self::Bezier(b) => numeric::BezierBuilder::open(b.start.at(v))
                .insts(b.insts.iter().map(|i| match i {
                    BezierInst::Line(p) => numeric::BezierInst::line(p.at(v)),
                    BezierInst::Curve(p, q, r) => {
                        numeric::BezierInst::curve(p.at(v), q.at(v), r.at(v))
                    }
                }))
                .into_outline(),
            Self::Stroked(e, w) => e.at(v).stroked(w.at(v)),
            Self::Transformed(e, t) => e.at(v).transformed(t.at(v)),
            Self::Union(a, b) => a.at(v).or(b.at(v)),
        }
    }
}
pub(crate) trait IntoOutline: Sized {
    fn into_outline(self) -> Arc<OutlineExpr>;
    fn stroked(self, w: impl Into<Scalar>) -> Arc<OutlineExpr> {
        Arc::new(OutlineExpr::Stroked(self.into_outline(), w.into()))
    }
    fn transformed(self, t: Affine2D) -> Arc<OutlineExpr> {
        Arc::new(OutlineExpr::Transformed(self.into_outline(), t))
    }
    fn or(self, b: impl IntoOutline) -> Arc<OutlineExpr> {
        Arc::new(OutlineExpr::Union(self.into_outline(), b.into_outline()))
    }
}
impl IntoOutline for Arc<OutlineExpr> {
    fn into_outline(self) -> Self {
        self
    }
}
impl IntoOutline for SpiroBuilder {
    fn into_outline(self) -> Arc<OutlineExpr> {
        Arc::new(OutlineExpr::Spiro(self))
    }
}
impl IntoOutline for BezierBuilder {
    fn into_outline(self) -> Arc<OutlineExpr> {
        Arc::new(OutlineExpr::Bezier(self))
    }
}
pub(crate) trait IntoOutlines: Sized {
    type Outlines: IntoIterator<Item = Arc<OutlineExpr>>;
    fn into_outlines(self) -> Self::Outlines;
    fn stroked(self, w: Scalar) -> impl Iterator<Item = Arc<OutlineExpr>> {
        self.into_outlines().into_iter().map(move |e| e.stroked(w))
    }
    fn transformed(self, t: Affine2D) -> impl Iterator<Item = Arc<OutlineExpr>> {
        self.into_outlines()
            .into_iter()
            .map(move |e| e.transformed(t.clone()))
    }
}
impl<T: IntoOutline, I: IntoIterator<Item = T>> IntoOutlines for I {
    type Outlines = std::iter::Map<I::IntoIter, fn(T) -> Arc<OutlineExpr>>;

    fn into_outlines(self) -> Self::Outlines {
        self.into_iter().map(T::into_outline)
    }
}
#[derive(Default)]
pub(crate) struct Glyph {
    pub(super) outlines: Vec<Arc<OutlineExpr>>,
}
impl Glyph {
    pub fn builder() -> Self {
        Self::default()
    }

    pub fn outline(mut self, e: impl IntoOutline) -> Self {
        self.outlines.push(e.into_outline());
        self
    }

    pub fn outlines(mut self, es: impl IntoOutlines) -> Self {
        self.outlines.extend(es.into_outlines());
        self
    }

    pub fn or_outlines(mut self, es: impl IntoOutlines) -> Self {
        self.outlines
            .extend(es.into_outlines().into_iter().reduce(|a, b| a.or(b)));
        self
    }

    pub fn build(self) -> Self {
        self
    }

    pub(super) fn at(&self, v: &[Sample]) -> ast::Glyph {
        ast::Glyph::builder()
            .outlines(self.outlines.iter().map(|o| o.at(v)))
            .build()
    }
}
