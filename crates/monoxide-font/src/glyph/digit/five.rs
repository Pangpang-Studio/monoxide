use monoxide_script::{curve, prelude::*};

use crate::{InputContext, prelude::*};

pub fn five(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        cap,
        sbl,
        sbr,
        stw,
        ovs,
        ..
    } = cx.settings().view();
    let half = stw / 2.;
    let left = sbl + half;
    let rx = mid - left;
    let bottom = half - ovs;
    let shoulder = cap * 0.58;
    let ry = (shoulder - bottom) / 2.;
    let p = |u, v| (mid + u * rx, bottom + v * ry);

    // The upright flag leads straight into the shoulder of the bowl.
    let spine = BezierBuilder::open((sbr - stw / 3., cap - half)).insts([
        bline!(left, cap - half),
        bline!(p(-1., 1.76)),
        curve!(p(-0.65, 1.95), p(-0.33, 2.), p(0., 2.)),
        curve!(p(0.64, 2.), p(1., 1.60), p(1., 1.03)),
        curve!(p(1., 0.33), p(0.68, 0.), p(0., 0.)),
        curve!(p(-0.62, 0.), p(-1., 0.34), p(-1., 0.86)),
    ]);
    Glyph::builder().outline(spine.stroked(stw)).build()
}
