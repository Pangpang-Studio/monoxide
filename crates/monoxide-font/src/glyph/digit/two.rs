use monoxide_script::{curve, prelude::*};

use crate::{InputContext, dir::Alignment, prelude::*, shape::Rect};

pub fn two(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        mid,
        cap,
        ovs,
        stw,
        ..
    } = cx.settings().view();
    let half = stw / 2.;
    let rx = mid - sbl - half;
    let top = cap + ovs - half;
    let spring = cap * 0.75;
    let right = mid + rx;
    let left = mid - rx;

    // Seat the end of the diagonal inside the bar, with the outside corner
    // of its butt cap exactly at the bar's top-left corner.
    let diagonal = Point2D::new(1.46 * rx, 0.40 * cap).to_vec2();
    let foot = Point2D::new(sbl, stw) - diagonal.normalize().turn_90() * half;
    let knee = foot + diagonal;
    let hook = BezierBuilder::open((left, spring))
        .insts([
            curve!(
                (left, top - 0.36 * (top - spring)),
                (mid - 0.55 * rx, top),
                (mid, top)
            ),
            curve!(
                (mid + 0.55 * rx, top),
                (right, top - 0.4 * (top - spring)),
                (right, spring)
            ),
            curve!((right, spring - cap * 0.12), knee + diagonal * 0.22, knee),
            bline!(foot),
        ])
        .stroked(stw);
    let bar = Rect::new((sbl, 0.), (sbr, 0.))
        .aligned(Alignment::Right)
        .stroked(stw);
    Glyph::builder()
        .or_outlines([hook, bar.into_outline()])
        .build()
}
