use crate::{
    design::*,
    dir::Alignment,
    glyph::z::ZShape,
    shape::{Rect, Slash, SlashAlignment},
};

pub fn seven(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        stw,
        cap,
        mid,
        ovs,
        ..
    } = cx.settings().view();

    let bar = Rect::new((sbl, cap), (sbr, cap)).aligned(Alignment::Left);
    let slash =
        Slash::new(mid - stw..sbr, Scalar::ZERO..cap - stw).with_aln(SlashAlignment::new(0.5, 1.));

    let serif_len = ZShape::new(sbl..sbr, Scalar::ZERO..cap, ovs, stw).serif_len();
    let serif = Rect::new((sbl, cap - serif_len - stw), (sbl, cap)).aligned(Alignment::Left);

    Glyph::builder()
        .or_outlines([
            serif.stroked(stw).into_outline(),
            bar.stroked(stw).into_outline(),
            slash.stroked(stw),
        ])
        .build()
}
