use monoxide_script::prelude::*;

use crate::{InputContext, dir::Alignment, glyph::n::NShape, prelude::*, shape::Rect};

pub fn h(cx: &InputContext) -> Glyph {
    let FontParamSettingsView { cap, .. } = cx.settings().view();

    Glyph::builder()
        .or_outlines(NShape::from_settings(cx.settings()).with_pipe_height(cap))
        .build()
}

pub fn h_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, cap, ..
    } = cx.settings().view();

    let left = Rect::new((sbl, 0.), (sbl, cap)).aligned(Alignment::Left);
    let right = Rect::new((sbr, 0.), (sbr, cap)).aligned(Alignment::Right);
    let bar = Rect::new((sbl, cap / 2.), (sbr, cap / 2.));

    Glyph::builder()
        .or_outlines([left, bar, right].map(|rect| rect.stroked(stw)))
        .build()
}

pub fn cyrl_dzhe_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        stw,
        cap,
        mid,
        dsc,
        ..
    } = cx.settings().view();

    let left = Rect::new((sbl, 0.), (sbl, cap)).aligned(Alignment::Left);
    let right = Rect::new((sbr, 0.), (sbr, cap)).aligned(Alignment::Right);
    let bottom = Rect::new((sbl, 0.), (sbr, 0.));
    let descender = Rect::new((mid, dsc), (mid, 0.));

    Glyph::builder()
        .or_outlines([left, right, bottom, descender].map(|rect| rect.stroked(stw).into_outline()))
        .build()
}

pub fn cyrl_pe_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, cap, ..
    } = cx.settings().view();

    let left = Rect::new((sbl, 0.), (sbl, cap)).aligned(Alignment::Left);
    let right = Rect::new((sbr, 0.), (sbr, cap)).aligned(Alignment::Right);
    let top = Rect::new((sbl, cap), (sbr, cap));

    Glyph::builder()
        .or_outlines([left, top, right].map(|rect| rect.stroked(stw)))
        .build()
}
