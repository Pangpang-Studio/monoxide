use monoxide_script::prelude::*;

use crate::{
    InputContext,
    dir::{Alignment, Dir},
    prelude::*,
    shape::Rect,
};

pub fn k(cx: &InputContext) -> Glyph {
    k_with_arm_height(cx, cx.settings().xh())
}

pub fn k_cap(cx: &InputContext) -> Glyph {
    k_with_arm_height(cx, cx.settings().cap())
}

fn k_with_arm_height(cx: &InputContext, height: f64) -> Glyph {
    let FontParamSettingsView {
        sbl,
        mid,
        sbr,
        stw,
        cap,
        ..
    } = cx.settings().view();

    let waist = height / 2.;
    let stem = Rect::new((sbl, 0.), (sbl, cap)).aligned(Alignment::Left);
    let bar = Rect::new((sbl, waist), (mid, waist));
    // Follow the right edge through the fork. Both arms grow inward by one
    // stroke width, including where the horizontal cuts meet the side bearing.
    let arms = SpiroBuilder::open().insts([
        corner!(sbr, 0.).aligned(Alignment::Right).heading(Dir::U),
        corner!(mid, waist),
        corner!(sbr, height).heading(Dir::U),
    ]);

    Glyph::builder()
        .or_outlines([
            stem.stroked(stw).into_outline(),
            bar.stroked(stw).into_outline(),
            arms.stroked(stw),
        ])
        .build()
}
