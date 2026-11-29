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

    // Overlap the bowl walls so the union has two separate counters even
    // after the contours are rounded to integer font coordinates.
    let slash = Slash::new(
        (o_cap_shape.left() + 0.85 * stw)..(o_cap_shape.right() - 0.85 * stw),
        (y - ry + end_curve_h)..(y + ry - end_curve_h),
    )
    .with_heading(Dir::L);

    Glyph::builder()
        .or_outlines([o_cap_shape.stroked(stw), slash.stroked(stw)])
        .build()
}
