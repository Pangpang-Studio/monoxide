use std::{ops::Range, sync::Arc};

use crate::{
    design::*,
    shape::{Slash, SlashAlignment},
};

pub fn v(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, xh, ..
    } = cx.settings().view();

    Glyph::builder()
        .or_outlines(VShape::new(sbl..sbr, Scalar::ZERO..xh).stroked(stw))
        .build()
}

pub fn v_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, cap, ..
    } = cx.settings().view();

    Glyph::builder()
        .or_outlines(VShape::new(sbl..sbr, Scalar::ZERO..cap).stroked(stw))
        .build()
}

pub struct VShape {
    xr: Range<Scalar>,
    yr: Range<Scalar>,
}

impl VShape {
    pub fn new(xr: Range<Scalar>, yr: Range<Scalar>) -> Self {
        Self { xr, yr }
    }
}

impl IntoOutlines for VShape {
    type Outlines = [Arc<OutlineExpr>; 2];

    fn into_outlines(self) -> Self::Outlines {
        let Self { xr, yr } = self;
        let mid = xr.start.midpoint(xr.end);

        let aln = 0.2;
        let slash =
            Slash::new(mid..xr.end, yr.clone()).with_aln(SlashAlignment::new(0.5, 1. - aln));
        let backslash = Slash {
            xr: xr.start..mid,
            ..slash.clone()
        }
        .back();

        [slash.into_outline(), backslash.into_outline()]
    }
}
