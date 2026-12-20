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
    let left = mid - rx;
    let right = mid + rx;
    let top = mih + ry;
    let bottom = mih - ry;
    let shoulder = mih + 0.5 * ry;
    let hip = mih - 0.5 * ry;
    let tip = right - 0.08 * rx;

    let spine = BezierBuilder::open((tip, top - 0.55 * ry)).insts([
        bline!(tip, top - 0.27 * ry),
        curve!(
            (tip - 0.24 * rx, top - 0.10 * ry),
            (mid + 0.32 * rx, top),
            (mid, top)
        ),
        curve!(
            (mid - 0.56 * rx, top),
            (left, top - 0.20 * ry),
            (left, shoulder)
        ),
        curve!(
            (left, shoulder - 0.68 * ry),
            (right, hip + 0.68 * ry),
            (right, hip)
        ),
        curve!(
            (right, bottom + 0.19 * ry),
            (mid + 0.57 * rx, bottom),
            (mid, bottom)
        ),
        curve!(
            (mid - 0.58 * rx, bottom),
            (left, bottom + 0.17 * ry),
            (left, hip)
        ),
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
    let left = mid - rx;
    let right = mid + rx;
    let top = y + ry;
    let bottom = y - ry;
    let shoulder = y + 0.54 * ry;
    let hip = y - 0.54 * ry;

    // Cubic handles for a quarter ellipse, meeting the spine vertically.
    let dx = 0.5523 * rx;
    let dy = 0.5523 * (top - shoulder);
    BezierBuilder::open((right, shoulder))
        .insts([
            curve!((right, shoulder + dy), (mid + dx, top), (mid, top)),
            curve!((mid - dx, top), (left, shoulder + dy), (left, shoulder)),
            curve!((left, y), (right, y), (right, hip)),
            curve!((right, hip - dy), (mid + dx, bottom), (mid, bottom)),
            curve!((mid - dx, bottom), (left, hip - dy), (left, hip)),
        ])
        .stroked(stw)
}
