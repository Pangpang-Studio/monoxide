use std::{ops::Range, sync::Arc};

use monoxide_script::{curve, prelude::*};

use crate::{InputContext, dir::Alignment, prelude::*};

pub fn square_bracket_l(cx: &InputContext) -> Glyph {
    bracket(
        cx,
        |xr, yr, stw| SquareBracketShape::new(xr, yr).stroked(stw),
        1.,
    )
}

pub fn square_bracket_r(cx: &InputContext) -> Glyph {
    bracket(
        cx,
        |xr, yr, stw| SquareBracketShape::new(xr, yr).stroked(stw),
        -1.,
    )
}

struct SquareBracketShape {
    pub xr: Range<f64>,
    pub yr: Range<f64>,
}

impl SquareBracketShape {
    pub fn new(xr: Range<f64>, yr: Range<f64>) -> Self {
        Self { xr, yr }
    }
}

impl IntoOutline for SquareBracketShape {
    fn into_outline(self) -> Arc<OutlineExpr> {
        let Range { start: x0, end: x1 } = self.xr;
        let Range { start: y0, end: y1 } = self.yr;

        let aln = if x0.total_cmp(&x1) == y0.total_cmp(&y1) {
            Alignment::Right
        } else {
            Alignment::Left
        };
        SpiroBuilder::open()
            .insts([
                corner!(x1, y1).aligned(aln),
                corner!(x0, y1),
                corner!(x0, y0),
                corner!(x1, y0),
            ])
            .into_outline()
    }
}

pub fn round_bracket_l(cx: &InputContext) -> Glyph {
    bracket(
        cx,
        |xr, yr, stw| RoundBracketShape::new(xr, yr).stroked(stw),
        1.,
    )
}

pub fn round_bracket_r(cx: &InputContext) -> Glyph {
    bracket(
        cx,
        |xr, yr, stw| RoundBracketShape::new(xr, yr).stroked(stw),
        -1.,
    )
}

struct RoundBracketShape {
    pub xr: Range<f64>,
    pub yr: Range<f64>,
}

impl RoundBracketShape {
    pub fn new(xr: Range<f64>, yr: Range<f64>) -> Self {
        Self { xr, yr }
    }
}

impl IntoOutline for RoundBracketShape {
    fn into_outline(self) -> Arc<OutlineExpr> {
        let Range { start: x0, end: x1 } = self.xr;
        let Range { start: y0, end: y1 } = self.yr;

        let aln = if x0.total_cmp(&x1) == y0.total_cmp(&y1) {
            Alignment::Right
        } else {
            Alignment::Left
        };
        SpiroBuilder::open()
            .insts([
                g4!(x1, y1).aligned(aln),
                g4!(x0, y0.midpoint(y1)),
                g4!(x1, y0),
            ])
            .into_outline()
    }
}
pub fn curly_bracket_l(cx: &InputContext) -> Glyph {
    bracket(cx, CurlyBracketShape::new, 1.)
}

pub fn curly_bracket_r(cx: &InputContext) -> Glyph {
    bracket(cx, CurlyBracketShape::new, -1.)
}

struct CurlyBracketShape {
    pub xr: Range<f64>,
    pub yr: Range<f64>,
    pub stw: f64,
}

impl CurlyBracketShape {
    pub fn new(xr: Range<f64>, yr: Range<f64>, stw: f64) -> Self {
        Self { xr, yr, stw }
    }
}

impl IntoOutline for CurlyBracketShape {
    fn into_outline(self) -> Arc<OutlineExpr> {
        let Range { start: x0, end: x1 } = self.xr;
        let Range { start: y0, end: y1 } = self.yr;
        let stw = self.stw;

        let x10s = (x1 - x0).signum();
        let y10s = (y1 - y0).signum();

        let x0 = x0 - stw * x10s / 2.;
        let x = x0.midpoint(x1);
        let y = y0.midpoint(y1);
        let y_tip = y1 - y10s * stw / 2.;
        let stem_x = x + x10s * stw / 4.;
        let lean = (x1 - x0) * 0.08;
        let cusp = x0 + x10s * stw / 4.;
        let half_height = y_tip - y;
        let curl = BezierBuilder::open((x1, y_tip))
            .insts([
                curve!(
                    (stem_x - lean, y_tip),
                    (stem_x - lean, y + 0.75 * half_height),
                    (stem_x, y + 0.5 * half_height),
                ),
                curve!(
                    (stem_x + lean, y + 0.25 * half_height),
                    (cusp.midpoint(stem_x), y),
                    (cusp, y)
                ),
                bline!(x0, y),
            ])
            .stroked(stw);

        curl.clone()
            .or(curl.transformed(Affine2D::reflect((x, y), (1., 0.))))
    }
}

fn bracket<S: IntoOutline>(
    cx: &InputContext,
    shape: impl FnOnce(Range<f64>, Range<f64>, f64) -> S,
    fact: f64,
) -> Glyph {
    let FontParamSettingsView {
        cap,
        dsc,
        sbl,
        mid,
        stw,
        ..
    } = cx.settings().view();

    let dx = fact * (mid - sbl) * 0.75;
    let dy = -dsc / 2.;
    Glyph::builder()
        .outline(shape(mid - dx..mid + dx, -dy..cap + dy, stw))
        .build()
}
