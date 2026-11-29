use std::sync::Arc;

use monoxide_script::prelude::*;

use crate::{
    InputContext,
    dir::{Alignment, Dir},
    glyph::{
        c::CShape,
        o::{IOShape, OCapShape},
    },
    prelude::*,
    shape::Rect,
};

pub fn two(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        stw,
        cap,
        mid,
        ovs,
        ..
    } = cx.settings().view();

    let hook = Hook::new((mid, cap / 2.), (mid - sbl, cap / 2.), ovs, stw);
    let bar = Rect::new((sbl, 0.), (sbr, 0.))
        .aligned(Alignment::Right)
        .stroked(stw);

    Glyph::builder()
        .or_outlines([hook.into_outline(), bar.into_outline()])
        .build()
}

struct Hook {
    o_shape: OCapShape,
    stw: f64,
}

impl Hook {
    pub fn new(center: impl Into<Point2D>, radii: impl Into<Point2D>, ovs: f64, stw: f64) -> Self {
        Self {
            o_shape: OCapShape::new(center, radii, ovs),
            stw,
        }
    }
}

impl IntoOutline for Hook {
    fn into_outline(self) -> Arc<OutlineExpr> {
        let stw = self.stw;
        let o_shape = self.o_shape;
        let Point2D { x, y } = o_shape.center();
        let Point2D { x: rx, y: ry } = o_shape.radii();
        let ovs = o_shape.ovs();

        let left = o_shape.left();
        let right = x + rx;
        let y_hi = y + ry;
        let y_lo = y - ry;
        let hook_h = CShape::from(o_shape).aperture_curve_h();

        // Trace the inside of the hook and continue along the upper edge of
        // the diagonal. The lower cut meets the base at its top-left corner.
        SpiroBuilder::open()
            .insts([
                g4!(left + stw, y_hi - hook_h)
                    .heading(Dir::U)
                    .aligned(Alignment::Right),
                g4!(x, y_hi + ovs - stw),
                g4!(right - stw, y_hi - hook_h),
                flat!(x - stw / 2., y_lo + ry * 0.7),
                corner!(left, y_lo + stw).heading(Dir::D),
            ])
            .stroked(stw)
    }
}
