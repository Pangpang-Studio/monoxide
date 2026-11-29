use crate::{
    design::*,
    glyph::{d::DShape, o::OCapShape},
    shape::{Slash, SlashAlignment},
};

pub fn q(cx: &InputContext) -> Glyph {
    let FontParamSettingsView { xh, mih, dsc, .. } = cx.settings.view();
    Glyph::builder()
        .or_outlines(
            DShape::from_settings(&cx.settings)
                .with_height(xh - dsc)
                .transformed(Affine2D::reflect((0., mih), (1., 0.))),
        )
        .build()
}

pub fn q_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        cap,
        ovs,
        ovh,
        sbl,
        sbr,
        stw,
        dsc,
        ..
    } = cx.settings().view();

    let o_cap = OCapShape::new((mid, cap / 2.), (mid - sbl, cap / 2.), ovs).with_ovh(ovh);
    let tail = Slash::new(mid..mid.midpoint(sbr), (dsc * 0.75)..Scalar::ZERO)
        .with_aln(SlashAlignment::symm(0.5))
        .back();

    Glyph::builder()
        .or_outlines([o_cap.stroked(stw), tail.stroked(stw)])
        .build()
}
