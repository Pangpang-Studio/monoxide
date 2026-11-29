use monoxide_script::{curve, prelude::*};

use crate::{InputContext, prelude::*};

pub(super) const TOP_BOWL_FRACTION: f64 = 0.48;

pub fn eight(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        ovs,
        sbl,
        stw,
        cap,
        ..
    } = cx.settings().view();
    let half_stroke = stw / 2.;
    let waist = cap * (1. - TOP_BOWL_FRACTION);
    let top_radius = (mid - sbl) * TOP_BOWL_FRACTION / (1. - TOP_BOWL_FRACTION) - half_stroke;
    let bottom_radius = mid - sbl - half_stroke;
    let upper = |u, v| {
        (
            mid + u * top_radius,
            waist + v * (cap + ovs - half_stroke - waist),
        )
    };
    let lower = |u, v| {
        (
            mid + u * bottom_radius,
            waist - v * (waist + ovs - half_stroke),
        )
    };

    // Cross the waist in the middle of each cubic. Each bowl then has
    // vertical tangents at its widest points and a horizontal extremum.
    let spine = BezierBuilder::closed(upper(0., 1.)).insts([
        curve!(upper(-0.63, 1.), upper(-1., 0.83), upper(-1., 0.54)),
        curve!(upper(-1., 0.08), lower(1., 0.08), lower(1., 0.54)),
        curve!(lower(1., 0.83), lower(0.62, 1.), lower(0., 1.)),
        curve!(lower(-0.62, 1.), lower(-1., 0.83), lower(-1., 0.54)),
        curve!(lower(-1., 0.08), upper(1., 0.08), upper(1., 0.54)),
        curve!(upper(1., 0.83), upper(0.63, 1.), upper(0., 1.)),
    ]);
    Glyph::builder().outline(spine.stroked(stw)).build()
}
