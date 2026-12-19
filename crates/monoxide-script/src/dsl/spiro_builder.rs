use std::sync::Arc;

use monoxide_curves::{
    SpiroCurve,
    point::{Point2D, Point2DExt},
};
use monoxide_spiro::{SpiroCp, SpiroCpTy};

use super::IntoOutline;
use crate::{ast::OutlineExpr, dsl::IntoStrokeAlignment};

#[derive(Debug, Clone)]
pub struct SpiroBuilder {
    curve: SpiroCurve,

    /// The author's intention of whether the curve should be closed or not.
    /// This does not have to match the actual curve data.
    /// When building, if this is false, the first and the last control points
    /// will be replaced with corresponding types.
    should_close: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpiroInst {
    pt: SpiroCp,
    opts: SpiroInstOpts,
}

impl From<SpiroCp> for SpiroInst {
    fn from(pt: SpiroCp) -> Self {
        Self {
            pt,
            opts: SpiroInstOpts::default(),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct SpiroInstOpts {
    heading: Option<Point2D>,
    width_factor: Option<f64>,
    alignment: Option<f64>,
}

/// Convenience macro to create a [`SpiroInst`] of type [`SpiroCpTy::Corner`].
///
/// # Examples
/// ```
/// # use monoxide_script::corner;
/// let p = corner!(3., 4.);
/// # _ = corner!(3., 4.,);
/// let pair = (3., 4.);
/// let q = corner!(pair);
/// # _ = corner!(pair,);
/// assert_eq!(p, q);
/// ```
#[macro_export]
macro_rules! corner {
    ($($body:tt)+) => {
        $crate::ctrl_pt!(|p| $crate::dsl::SpiroInst::from(::monoxide_spiro::SpiroCpTy::Corner.at(p)), $($body)+)
    };
}

/// Convenience macro to create a [`SpiroInst`] of type [`SpiroCpTy::G4`].
///
/// See [`corner`] for usage examples of this macro.
#[macro_export]
macro_rules! g4 {
    ($($body:tt)+) => {
        $crate::ctrl_pt!(|p| $crate::dsl::SpiroInst::from(::monoxide_spiro::SpiroCpTy::G4.at(p)), $($body)+)
    };
}

/// Convenience macro to create a [`SpiroInst`] of type [`SpiroCpTy::G2`].
///
/// See [`corner`] for usage examples of this macro.
#[macro_export]
macro_rules! g2 {
    ($($body:tt)+) => {
        $crate::ctrl_pt!(|p| $crate::dsl::SpiroInst::from(::monoxide_spiro::SpiroCpTy::G2.at(p)), $($body)+)
    };
}

/// Convenience macro to create a [`SpiroInst`] of type [`SpiroCpTy::Left`].
///
/// See [`corner`] for usage examples of this macro.
#[macro_export]
macro_rules! flat {
    ($($body:tt)+) => {
        $crate::ctrl_pt!(|p| $crate::dsl::SpiroInst::from(::monoxide_spiro::SpiroCpTy::Left.at(p)), $($body)+)
    };
}

/// Convenience macro to create a [`SpiroInst`] of type [`SpiroCpTy::Right`].
///
/// See [`corner`] for usage examples of this macro.
#[macro_export]
macro_rules! curl {
    ($($body:tt)+) => {
        $crate::ctrl_pt!(|p| $crate::dsl::SpiroInst::from(::monoxide_spiro::SpiroCpTy::Right.at(p)), $($body)+)
    };
}

/// Convenience macro to create an anchor: a pair of [`SpiroInst`]s of type
/// [`SpiroCpTy::Anchor`] and [`SpiroCpTy::Handle`], as an array.
///
/// An anchor is a point with a fixed `tangent` and zero curvature on both
/// sides, i.e. as if a [`flat`] and a [`curl`] are at the same point. The
/// tangent only gives a direction, but it must not be zero.
///
/// The pair is a single knot of the curve. Add it with
/// [`SpiroBuilder::insts`]. Attributes such as [`SpiroInst::aligned`] and
/// [`SpiroInst::heading`] are taken from the anchor; the handle ignores them,
/// so they can be set on the pair with [`array::map`].
///
/// # Examples
/// ```
/// # use monoxide_script::{anchor, dsl::SpiroBuilder, g4};
/// let curve = SpiroBuilder::open()
///     .insts(anchor!((3., 4.), (0., 1.)).map(|i| i.width(1.2)))
///     .insts([g4!(5., 6.)])
///     .build();
/// # _ = curve;
/// ```
#[macro_export]
macro_rules! anchor {
    ($pt:expr, $tangent:expr $(,)?) => {
        $crate::dsl::SpiroInst::anchor($pt, $tangent)
    };
}

impl SpiroInst {
    /// Creates an anchor at `pt` with the given `tangent`, as the anchor
    /// followed by its handle.
    ///
    /// See [`anchor`] for details.
    pub fn anchor(pt: impl Into<Point2D>, tangent: impl Into<Point2D>) -> [Self; 2] {
        let (pt, tangent) = (pt.into(), tangent.into());
        let handle = Point2D::new(pt.x + tangent.x, pt.y + tangent.y);
        [
            SpiroCpTy::Anchor.at(pt).into(),
            SpiroCpTy::Handle.at(handle).into(),
        ]
    }

    pub fn heading(mut self, pt: impl Into<Point2D>) -> Self {
        self.opts.heading = Some(pt.into());
        self
    }

    pub fn aligned(mut self, align: impl IntoStrokeAlignment) -> Self {
        self.opts.alignment = Some(align.into_alignment());
        self
    }

    pub fn width(mut self, width: f64) -> Self {
        self.opts.width_factor = Some(width);
        self
    }
}

impl SpiroBuilder {
    pub fn open() -> Self {
        Self::new(false)
    }

    pub fn closed() -> Self {
        Self::new(true)
    }

    fn new(should_close: bool) -> Self {
        Self {
            should_close,
            curve: SpiroCurve::default(),
        }
    }

    pub fn inst(mut self, inst: SpiroInst) -> Self {
        // Attributes are indexed by knots, not by control points.
        let point_idx = self.curve.knot_count();
        self.curve.points.push(inst.pt);
        if inst.pt.ty == SpiroCpTy::Handle {
            return self;
        }

        if let Some(tan) = inst.opts.heading {
            self.curve.tangents.insert(point_idx, tan.normalize());
        }
        if let Some(attr) = inst.opts.width_factor {
            self.curve.width_factors.insert(point_idx, attr);
        }
        if let Some(align) = inst.opts.alignment {
            self.curve.alignment.insert(point_idx, align);
        }
        self
    }

    pub fn insts(mut self, insts: impl IntoIterator<Item = SpiroInst>) -> Self {
        for inst in insts {
            self = self.inst(inst);
        }
        self
    }

    pub fn build(mut self) -> OutlineExpr {
        if !self.should_close && !self.curve.points.is_empty() {
            // If the first or the last instruction is an anchor, its handle is
            // replaced instead, which keeps the tangent at the end.
            self.curve.points.last_mut().unwrap().ty = SpiroCpTy::EndOpen;
            self.curve.points.first_mut().unwrap().ty = SpiroCpTy::Open;
        }
        OutlineExpr::Spiro(self.curve)
    }
}

impl IntoOutline for SpiroBuilder {
    fn into_outline(self) -> Arc<OutlineExpr> {
        Arc::new(self.build())
    }
}
