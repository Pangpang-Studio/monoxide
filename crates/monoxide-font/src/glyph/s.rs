use std::sync::Arc;

use monoxide_script::{curve, prelude::*};

use crate::{InputContext, prelude::*};

pub fn s(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        mih,
        ovs,
        sbl,
        stw,
        ..
    } = cx.settings().view();

    let rx = mid - sbl - stw / 2.;
    let ry = mih + ovs - stw / 2.;
    // The hook leaves the top bowl slightly left of center.
    let upper_mid = mid - 0.02 * rx;
    let upper_rx = 0.92 * rx;
    let left = upper_mid - upper_rx;
    let tip = upper_mid + upper_rx;
    let right = mid + rx;
    let top = mih + ry;
    let bottom = mih - ry;
    let shoulder = mih + 0.535 * ry;
    let hip = mih - 0.485 * ry;
    let lower_dy = 0.55 * (hip - bottom);

    let spine = BezierBuilder::open((tip, mih + 0.455 * ry)).insts([
        bline!(tip, mih + 0.70 * ry),
        curve!(
            (tip - 0.22 * rx, top - 0.14 * ry),
            (upper_mid + 0.35 * rx, top),
            (upper_mid, top)
        ),
        curve!(
            (upper_mid - 0.55 * upper_rx, top),
            (left, shoulder + 0.55 * (top - shoulder)),
            (left, shoulder)
        ),
        curve!(
            (left, shoulder - 0.66 * ry),
            (right, hip + 0.675 * ry),
            (right, hip)
        ),
        curve!(
            (right, hip - lower_dy),
            (mid + 0.55 * rx, bottom),
            (mid, bottom)
        ),
        curve!(
            (mid - 0.55 * rx, bottom),
            (mid - rx, hip - lower_dy),
            (mid - rx, hip)
        ),
        bline!(mid - rx, mih - 0.47 * ry),
    ]);

    Glyph::builder().outline(spine.stroked(stw)).build()
}

pub fn s_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        ovs,
        sbl,
        stw,
        cap,
        ..
    } = cx.settings().view();

    Glyph::builder()
        .outline(round_s(mid, cap / 2., mid - sbl, cap / 2. + ovs, stw))
        .build()
}

/// The round S shared by the capital and the dollar sign.
pub(super) fn round_s(mid: f64, y: f64, rx: f64, ry: f64, stw: f64) -> Arc<OutlineExpr> {
    let rx = rx - stw / 2.;
    let ry = ry - stw / 2.;
    // A 90% centerline radius gives the upper bowl about 92% of the
    // lower bowl's outside width at the regular stroke weight.
    let upper_rx = 0.90 * rx;
    let left = mid - upper_rx;
    let tip = mid + upper_rx;
    let right = mid + rx;
    let top = y + ry;
    let bottom = y - ry;
    let shoulder = y + 0.58 * ry;
    let hip = y - 0.50 * ry;

    let upper_dx = 0.57 * upper_rx;
    let upper_dy = 0.57 * (top - shoulder);
    let lower_dx = 0.57 * rx;
    let lower_dy = 0.57 * (hip - bottom);
    BezierBuilder::open((tip, y + 0.46 * ry))
        .insts([
            bline!(tip, shoulder),
            curve!(
                (tip, shoulder + upper_dy),
                (mid + upper_dx, top),
                (mid, top)
            ),
            curve!(
                (mid - upper_dx, top),
                (left, shoulder + upper_dy),
                (left, shoulder)
            ),
            curve!(
                (left, shoulder - 0.62 * ry),
                (right, hip + 0.65 * ry),
                (right, hip)
            ),
            curve!(
                (right, hip - lower_dy),
                (mid + lower_dx, bottom),
                (mid, bottom)
            ),
            curve!(
                (mid - lower_dx, bottom),
                (mid - rx, hip - lower_dy),
                (mid - rx, hip)
            ),
            bline!(mid - rx, y - 0.43 * ry),
        ])
        .stroked(stw)
}
