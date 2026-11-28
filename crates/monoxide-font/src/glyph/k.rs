use std::{ops::Range, sync::Arc};

use monoxide_script::prelude::*;

use crate::{
    InputContext,
    dir::{Alignment, Dir},
    math::mix,
    prelude::*,
    shape::Rect,
};

pub fn k(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        xh,
        mih,
        stw,
        cap,
        ..
    } = cx.settings().view();

    let pipe = Rect::new((sbl + stw / 4., 0.), (sbl + stw / 4., cap)).aligned(Alignment::Left);
    let chevron = Chevron::new(mix(sbr, sbl, 0.1) + stw..sbr, 0.0..xh);
    let bar = Rect::new((sbl + stw / 4., mih), chevron.corner() + (stw, 0.));

    Glyph::builder()
        .or_outlines([
            pipe.stroked(stw).into_outline(),
            bar.stroked(stw * 0.9).into_outline(),
            // TODO: Find out how the scaling factors are determined.
            chevron.stroked(stw * 0.9),
        ])
        .build()
}

pub fn k_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, cap, ..
    } = cx.settings().view();

    let pipe = Rect::new((sbl + stw / 4., 0.), (sbl + stw / 4., cap)).aligned(Alignment::Left);
    let chevron = Chevron::new(mix(sbr, sbl, 0.1) + stw..sbr, 0.0..cap);
    let bar = Rect::new((sbl + stw / 4., cap / 2.), chevron.corner() + (stw, 0.));

    Glyph::builder()
        .or_outlines([
            pipe.stroked(stw).into_outline(),
            bar.stroked(stw * 0.9).into_outline(),
            // TODO: Find out how the scaling factors are determined.
            chevron.stroked(stw * 0.9),
        ])
        .build()
}

pub fn cyrl_zhe_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        stw,
        cap,
        mid,
        ..
    } = cx.settings().view();

    let pipe = Rect::new((mid, 0.), (mid, cap));
    let bar = Rect::new(
        (mix(mid, sbl, 0.4), cap / 2.),
        (mix(mid, sbr, 0.4), cap / 2.),
    );
    let right = Chevron::new(mix(mid, sbr, 0.5)..sbr, 0.0..cap).stroked(stw * 0.9);
    let left = right
        .clone()
        .transformed(Affine2D::reflect((mid, 0.), (0., 1.)));

    Glyph::builder()
        .or_outlines([
            pipe.stroked(stw).into_outline(),
            bar.stroked(stw).into_outline(),
            left,
            right,
        ])
        .build()
}

#[derive(Clone, Debug)]
pub struct Chevron {
    pub xr: Range<f64>,
    pub yr: Range<f64>,
}

impl Chevron {
    pub fn new(xr: Range<f64>, yr: Range<f64>) -> Self {
        Self { xr, yr }
    }

    pub const fn corner(&self) -> Point2D {
        let Range { start: y0, end: y1 } = self.yr;
        Point2D::new(self.xr.start, y0.midpoint(y1))
    }
}

impl IntoOutline for Chevron {
    fn into_outline(self) -> Arc<OutlineExpr> {
        let Range { start: x0, end: x1 } = self.xr;
        let Range { start: y0, end: y1 } = self.yr;

        SpiroBuilder::open()
            .insts([
                corner!(x1, y0).aligned(Alignment::Right).heading(Dir::U),
                corner!(x0, y0.midpoint(y1)).aligned(Alignment::Left),
                corner!(x1, y1).aligned(Alignment::Right).heading(Dir::D),
            ])
            .build()
            .into_outline()
    }
}
