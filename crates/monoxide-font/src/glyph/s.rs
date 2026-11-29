use std::sync::Arc;

use monoxide_script::{curve, prelude::*};

use crate::{InputContext, prelude::*};

pub fn s(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        mih,
        stw,
        sbl,
        ovs,
        ..
    } = cx.settings().view();
    let rx = mid - sbl - stw / 2.;
    let ry = mih + ovs - stw / 2.;
    let p = |u, v| (mid + u * rx, mih + v * ry);

    // The short vertical terminal distinguishes the lowercase s. Its corner
    // leads into a continuous curve through the waist and lower bowl.
    let spine = BezierBuilder::open(p(0.81, 0.44)).insts([
        bline!(p(0.81, 0.73)),
        curve!(p(0.54, 0.94), p(0.20, 1.), p(-0.02, 1.)),
        curve!(p(-0.56, 1.), p(-0.93, 0.81), p(-0.93, 0.53)),
        curve!(p(-0.93, -0.23), p(1., 0.23), p(1., -0.52)),
        curve!(p(1., -0.83), p(0.61, -1.), p(0., -1.)),
        curve!(p(-0.55, -1.), p(-1., -0.79), p(-1., -0.53)),
    ]);
    Glyph::builder().outline(spine.stroked(stw)).build()
}

pub fn s_cap(cx: &InputContext) -> Glyph {
    let params = cx.settings().view();
    Glyph::builder()
        .outline(capital_s(&params, params.cap / 2.))
        .build()
}

/// The dollar shares the capital S spine, compressed vertically between its
/// ticks.
pub(super) fn capital_s(params: &FontParamSettingsView, half_height: f64) -> Arc<OutlineExpr> {
    let FontParamSettingsView {
        mid,
        cap,
        sbl,
        stw,
        ovs,
        ..
    } = *params;
    let rx = mid - sbl - stw / 2.;
    let ry = half_height + ovs - stw / 2.;
    let p = |u, v| (mid + u * rx, cap / 2. + v * ry);

    BezierBuilder::open(p(0.96, 0.55))
        .insts([
            curve!(p(0.96, 0.80), p(0.56, 1.), p(0., 1.)),
            curve!(p(-0.57, 1.), p(-0.98, 0.81), p(-0.98, 0.54)),
            curve!(p(-0.98, -0.02), p(1., 0.02), p(1., -0.54)),
            curve!(p(1., -0.81), p(0.56, -1.), p(0., -1.)),
            curve!(p(-0.55, -1.), p(-1., -0.80), p(-1., -0.54)),
        ])
        .stroked(stw)
}
