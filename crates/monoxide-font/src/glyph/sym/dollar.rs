use monoxide_script::prelude::*;

use super::tick::Tick;
use crate::{InputContext, glyph::s::capital_s, prelude::*};

pub fn dollar(cx: &InputContext) -> Glyph {
    let params = cx.settings().view();
    let FontParamSettingsView {
        mid, dsc, cap, stw, ..
    } = params;

    let tick_hi = {
        let top = (mid, cap - dsc / 2.);
        let bot = Point2D::from(top) - (0., 0.35);
        Tick::new(top, bot).stroked(stw).into_outline()
    };
    let tick_lo = tick_hi
        .clone()
        .transformed(Affine2D::reflect((mid, cap / 2.), (1., 0.)));

    Glyph::builder()
        .or_outlines([tick_hi, capital_s(&params, cap * 0.45), tick_lo])
        .build()
}
