use std::f64::consts::PI;

use crate::{design::*, glyph::digit::nine::NineShape};

pub fn six(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        stw,
        cap,
        mid,
        ovs,
        ..
    } = cx.settings().view();

    Glyph::builder()
        .or_outlines(
            NineShape::new(sbl..sbr, Scalar::ZERO..cap, mid - stw / 2., ovs)
                .stroked(stw)
                .transformed(Affine2D::rotate_about(PI, (mid, cap / 2.))),
        )
        .build()
}
