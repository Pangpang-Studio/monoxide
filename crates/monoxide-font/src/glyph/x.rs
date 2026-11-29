use std::{ops::Range, sync::Arc};

use crate::{
    design::*,
    shape::{Slash, SlashAlignment},
};

pub fn x(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, xh, ..
    } = cx.settings().view();

    Glyph::builder()
        .or_outlines(XShape::new(sbl..sbr, Scalar::ZERO..xh).stroked(stw))
        .build()
}

pub fn x_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, cap, ..
    } = cx.settings().view();

    Glyph::builder()
        .or_outlines(XShape::new(sbl..sbr, Scalar::ZERO..cap).stroked(stw))
        .build()
}

struct XShape {
    xr: Range<Scalar>,
    yr: Range<Scalar>,
}

impl XShape {
    fn new(xr: Range<Scalar>, yr: Range<Scalar>) -> Self {
        Self { xr, yr }
    }
}

impl IntoOutlines for XShape {
    type Outlines = [Arc<OutlineExpr>; 2];

    fn into_outlines(self) -> Self::Outlines {
        let slash = Slash::new(self.xr, self.yr).with_aln(SlashAlignment::symm(0.2));
        let backslash = slash.clone().back();

        [slash.into_outline(), backslash.into_outline()]
    }
}
