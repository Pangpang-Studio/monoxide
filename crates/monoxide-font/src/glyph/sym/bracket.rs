use std::sync::Arc;

use crate::{design::*, dir::Alignment};

enum Side {
    Opening,
    Closing,
}
struct Bracket {
    x0: Scalar,
    x1: Scalar,
    y0: Scalar,
    y1: Scalar,
    stw: Scalar,
    sign: f64,
    alignment: Alignment,
}
impl Bracket {
    fn new(cx: &InputContext, side: Side) -> Self {
        let FontParamSettingsView {
            cap,
            dsc,
            sbl,
            mid,
            stw,
            ..
        } = cx.settings().view();
        let (sign, alignment) = match side {
            Side::Opening => (1., Alignment::Right),
            Side::Closing => (-1., Alignment::Left),
        };
        let dx = sign * (mid - sbl) * 0.75;
        let dy = -dsc / 2.;
        Self {
            x0: mid - dx,
            x1: mid + dx,
            y0: -dy,
            y1: cap + dy,
            stw,
            sign,
            alignment,
        }
    }

    fn square(self) -> Arc<OutlineExpr> {
        let Self {
            x0,
            x1,
            y0,
            y1,
            alignment,
            stw,
            ..
        } = self;
        SpiroBuilder::open()
            .insts([
                corner!(x1, y1).aligned(alignment),
                corner!(x0, y1),
                corner!(x0, y0),
                corner!(x1, y0),
            ])
            .stroked(stw)
    }

    fn round(self) -> Arc<OutlineExpr> {
        let Self {
            x0,
            x1,
            y0,
            y1,
            alignment,
            stw,
            ..
        } = self;
        SpiroBuilder::open()
            .insts([
                g4!(x1, y1).aligned(alignment),
                g4!(x0, y0.midpoint(y1)),
                g4!(x1, y0),
            ])
            .stroked(stw)
    }

    fn curly(self) -> Arc<OutlineExpr> {
        let Self {
            x0,
            x1,
            y0,
            y1,
            sign,
            stw,
            ..
        } = self;
        let x0 = x0 - stw * sign / 2.;
        let x = x0.midpoint(x1);
        let y = y0.midpoint(y1);
        let y_tip = y1 - stw / 2.;
        let stem_x = x + sign * stw / 4.;
        let lean = (x1 - x0) * 0.08;
        let cusp = x0 + sign * stw / 4.;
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
pub fn square_bracket_l(cx: &InputContext) -> Glyph {
    Glyph::builder()
        .outline(Bracket::new(cx, Side::Opening).square())
        .build()
}
pub fn square_bracket_r(cx: &InputContext) -> Glyph {
    Glyph::builder()
        .outline(Bracket::new(cx, Side::Closing).square())
        .build()
}
pub fn round_bracket_l(cx: &InputContext) -> Glyph {
    Glyph::builder()
        .outline(Bracket::new(cx, Side::Opening).round())
        .build()
}
pub fn round_bracket_r(cx: &InputContext) -> Glyph {
    Glyph::builder()
        .outline(Bracket::new(cx, Side::Closing).round())
        .build()
}
pub fn curly_bracket_l(cx: &InputContext) -> Glyph {
    Glyph::builder()
        .outline(Bracket::new(cx, Side::Opening).curly())
        .build()
}
pub fn curly_bracket_r(cx: &InputContext) -> Glyph {
    Glyph::builder()
        .outline(Bracket::new(cx, Side::Closing).curly())
        .build()
}
