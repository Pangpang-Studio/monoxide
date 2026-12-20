use monoxide_script::prelude::*;

use crate::{
    InputContext,
    dir::Dir,
    glyph::o::{IOShape, OCapShape},
    prelude::*,
    shape::Slash,
};

pub fn zero(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        cap,
        ovs,
        ovh,
        sbl,
        stw,
        ..
    } = cx.settings().view();

    let o_cap_shape = OCapShape::new((mid, cap / 2.), (mid - sbl, cap / 2.), ovs).with_ovh(ovh);
    let o_shape = &o_cap_shape.o_shape;
    let Point2D { y, .. } = o_shape.center();
    let Point2D { y: ry, .. } = o_shape.radii();

    let end_curve_h = o_cap_shape.end_curve_h();

    // Embed both caps in the bowl so rounding to the font grid cannot leave a slit.
    let dx = o_cap_shape.right() - o_cap_shape.left() - 2. * stw;
    let dy = 2. * (ry - end_curve_h);
    let extension = 0.5 * stw / dx.hypot(dy);
    let slash = Slash::new(
        (o_cap_shape.left() + stw - dx * extension)..(o_cap_shape.right() - stw + dx * extension),
        (y - ry + end_curve_h - dy * extension)..(y + ry - end_curve_h + dy * extension),
    )
    .with_heading(Dir::L);

    Glyph::builder()
        .or_outlines([o_cap_shape.stroked(stw), slash.stroked(stw)])
        .build()
}
