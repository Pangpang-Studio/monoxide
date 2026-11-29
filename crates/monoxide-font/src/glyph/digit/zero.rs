use crate::{
    design::*,
    dir::Dir,
    glyph::o::{IOShape, OCapShape},
    shape::{Slash, SlashAlignment},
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
    let diagonal = Vector::new(dx, dy);
    let extension = diagonal * (0.5 * stw / diagonal.length());
    let start = Position::from((o_cap_shape.left() + stw, y - ry + end_curve_h)) - extension;
    let end = Position::from((o_cap_shape.right() - stw, y + ry - end_curve_h)) + extension;
    let slash = Slash::between(
        start,
        end,
        Dir::L,
        SlashAlignment {
            bot: 0.0.into(),
            top: 1.0.into(),
        },
    );

    Glyph::builder()
        .or_outlines([o_cap_shape.stroked(stw), slash.stroked(stw)])
        .build()
}
