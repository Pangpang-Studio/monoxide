use std::sync::Arc;

use crate::{
    design::*,
    glyph::o::{IOShape, OCapShape},
    math::mix,
};

pub fn eight(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        ovs,
        sbl,
        stw,
        cap,
        ..
    } = cx.settings().view();

    let radii = (mid - sbl - stw / 2., (cap - stw) / 2.);
    Glyph::builder()
        .outline(EightShape::new((mid, cap / 2.), radii, ovs).stroked(stw))
        .build()
}

pub struct EightShape<O = OCapShape> {
    pub o_shape: O,
}

impl EightShape {
    pub const TOP_CIRCLE_FACT: f64 = 0.48;

    pub fn new(center: impl Into<Point2D>, radii: impl Into<Point2D>, ovs: Scalar) -> Self {
        Self {
            o_shape: OCapShape::new(center, radii, ovs),
        }
    }
}

impl IntoOutline for EightShape {
    fn into_outline(self) -> Arc<OutlineExpr> {
        let o_shape = self.o_shape;
        let Point2D { x, y } = o_shape.center();
        let Point2D { x: rx, y: ry } = o_shape.radii();
        let ovs = o_shape.ovs();
        let end_curve_h = mix(o_shape.end_curve_h(), ry, 0.1);

        let top_fact = Self::TOP_CIRCLE_FACT;
        let top_ratio = top_fact / (1. - top_fact);
        let end_curve_h_top = end_curve_h * top_fact;
        let end_curve_h_bot = end_curve_h - end_curve_h_top;

        let left = o_shape.left();
        let right = o_shape.right();
        let left1 = mix(x - rx, x, top_ratio);
        let right1 = mix(x + rx, x, top_ratio);
        let y_hi = y + ry;
        let y_lo = y - ry;
        let y = mix(y_lo, y_hi, top_fact);

        // Carry a short diagonal through each crossing to point the two counters.
        let dx = 0.15 * rx;
        let dy = 0.38 * dx;
        let crossing = Position::from((x, y));
        let rising = Vector::new(dx, dy);
        let falling = Vector::new(dx, -dy);

        SpiroBuilder::closed()
            .insts([
                // Top arc
                flat!(right1, y + end_curve_h_top).width(1.),
                curl!(right1, y_hi - end_curve_h_top),
                g4!(x, y_hi + ovs),
                flat!(left1, y_hi - end_curve_h_top),
                curl!(left1, y + end_curve_h_top).width(1.),
                // Midpoint
                g4!(crossing - falling).width(0.8),
                g4!(crossing + falling).width(0.8),
                // Bottom arc
                flat!(right, y - end_curve_h_bot).width(1.),
                curl!(right, y_lo + end_curve_h_bot),
                g4!(x, y_lo - ovs),
                flat!(left, y_lo + end_curve_h_bot),
                curl!(left, y - end_curve_h_bot).width(1.),
                // Midpoint
                g4!(crossing - rising).width(0.8),
                g4!(crossing + rising).width(0.8),
            ])
            .into_outline()
    }
}
