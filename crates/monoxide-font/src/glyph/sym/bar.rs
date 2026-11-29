use std::ops::Range;

use crate::{design::*, dir::Alignment, shape::Rect};

pub fn dash(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, sbr, stw, cap, ..
    } = cx.settings().view();

    Glyph::builder()
        .outline(hbar(sbl..sbr, cap / 2.).stroked(stw))
        .build()
}

pub fn underscore(cx: &InputContext) -> Glyph {
    let FontParamSettingsView { sbl, sbr, stw, .. } = cx.settings().view();

    Glyph::builder()
        .outline(
            hbar(sbl..sbr, Scalar::ZERO)
                .stroked(stw)
                .aligned(Alignment::Left),
        )
        .build()
}

pub fn pipe(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        cap, dsc, mid, stw, ..
    } = cx.settings().view();

    let dy = -dsc / 2.;
    Glyph::builder()
        .outline(vbar(mid, -dy..cap + dy).stroked(stw))
        .build()
}

pub fn equal(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        mid,
        sbr,
        stw,
        cap,
        ..
    } = cx.settings().view();

    let xr = sbl..sbr;
    let y = cap / 2.;
    let dy = (mid - sbl) / 2.;

    Glyph::builder()
        .or_outlines([hbar(xr.clone(), y - dy), hbar(xr, y + dy)].map(|it| it.stroked(stw)))
        .build()
}

pub fn plus(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        mid,
        sbr,
        stw,
        cap,
        ..
    } = cx.settings().view();

    let y = cap / 2.;
    let r = mid - sbl;

    Glyph::builder()
        .or_outlines([hbar(sbl..sbr, y), vbar(mid, y - r..y + r)].map(|it| it.stroked(stw)))
        .build()
}

pub fn hash(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        wth,
        sbl,
        sbr,
        mid,
        stw,
        cap,
        ..
    } = cx.settings().view();

    let gap = (mid - sbl) / 2.;
    let left = mid - gap;
    let right = mid + gap;
    let y0 = cap * 0.3;
    let y1 = cap - y0;

    let xr = sbl.midpoint(0.)..sbr.midpoint(wth);
    let yr = Scalar::ZERO..cap;

    Glyph::builder()
        .or_outlines(
            [
                vbar(left, yr.clone()),
                vbar(right, yr),
                hbar(xr.clone(), y0),
                hbar(xr, y1),
            ]
            .map(|it| it.stroked(stw)),
        )
        .build()
}

fn hbar(xr: Range<Scalar>, y: Scalar) -> Rect {
    Rect::new((xr.start, y), (xr.end, y))
}

fn vbar(x: Scalar, yr: Range<Scalar>) -> Rect {
    Rect::new((x, yr.start), (x, yr.end))
}
