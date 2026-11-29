use crate::{design::*, glyph::l::LShape, math::mix, shape::Ring};

pub fn i(cx: &InputContext) -> Glyph {
    let settings = cx.settings();
    let FontParamSettingsView {
        sbl, sbr, stw, xh, ..
    } = settings.view();

    Glyph::builder()
        .or_outlines(LShape::new(sbl..sbr, Scalar::ZERO..xh).stroked(stw))
        .outline(dot(settings))
        .build()
}

pub fn i_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, cap, ..
    } = cx.settings().view();

    Glyph::builder()
        .or_outlines(
            LShape::new(sbl..sbr, Scalar::ZERO..cap)
                .with_top_bar_scale((-1.)..1.)
                .stroked(stw),
        )
        .build()
}

pub fn dot(settings: &FontParamSettings) -> Ring {
    let FontParamSettingsView {
        cap, dtr, mid, sbl, ..
    } = settings.view();
    Ring::at((mix(mid, sbl, 0.97), 0.97 * cap), (dtr, dtr))
}
