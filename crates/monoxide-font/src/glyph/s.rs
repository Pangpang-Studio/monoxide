use std::sync::Arc;

use monoxide_script::prelude::*;

use crate::{
    InputContext,
    dir::{Alignment, Dir},
    glyph::{
        c::CShape,
        o::{IOShape, OCapShape, OShape},
    },
    math::mix,
    prelude::*,
};

pub fn s(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        mih,
        ovs,
        sbl,
        stw,
        ..
    } = cx.settings().view();

    Glyph::builder()
        .outline(HookedSShape::new((mid, mih), (mid - sbl, mih), ovs).stroked(stw))
        .build()
}

pub fn s_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        mid,
        ovs,
        sbl,
        stw,
        cap,
        ..
    } = cx.settings().view();

    Glyph::builder()
        .outline(SShape::new((mid, cap / 2.), (mid - sbl, cap / 2.), ovs).stroked(stw))
        .build()
}

struct HookedSShape {
    pub o_shape: OShape,
}

impl HookedSShape {
    pub const TOP_CIRCLE_FACT: f64 = 0.49;

    pub fn new(center: impl Into<Point2D>, radii: impl Into<Point2D>, ovs: f64) -> Self {
        Self {
            o_shape: OShape::new(center, radii, ovs),
        }
    }
}

impl IntoOutline for HookedSShape {
    fn into_outline(self) -> Arc<OutlineExpr> {
        let o_shape = self.o_shape;
        let Point2D { x, y } = o_shape.center();
        let Point2D { x: rx, y: ry } = o_shape.radii();
        let ovs = o_shape.ovs();
        let mid_curve_w = o_shape.mid_curve_w();
        let mid_curve_h = o_shape.mid_curve_h();
        let end_curve_h = mix(o_shape.end_curve_h(), ry, 0.1);

        let top_fact = Self::TOP_CIRCLE_FACT;
        let top_ratio = top_fact / (1. - top_fact);
        let mid_curve_h_top = mid_curve_h * top_fact;
        let mid_curve_h_bot = mid_curve_h - mid_curve_h_top;
        let mid_curve_h_top = mid_curve_h_top * 1.25;
        let end_curve_h_top = end_curve_h * top_fact;
        let end_curve_h_bot = end_curve_h - end_curve_h_top;

        let left = o_shape.left();
        let right = o_shape.right();
        let left1 = mix(x - rx, x, top_ratio);
        let right1 = mix(x + rx, x, top_ratio);
        let y_hi = y + ry;
        let y_lo = y - ry;
        let y = mix(y_lo, y_hi, top_fact);

        let c_shape = CShape { o_shape };
        let aperture_curve_h_hi = c_shape.aperture_curve_h_hi();

        let mx = x / 3.;
        let my = y / 200.;
        let m_aln = 0.25;

        SpiroBuilder::open()
            .insts([
                // Top arc
                g4!(right1, y_hi - aperture_curve_h_hi * 0.75),
                flat!(right1, y + end_curve_h_top).aligned(Alignment::Right),
                curl!(right1, y_hi - end_curve_h_top),
                g4!(x + mid_curve_w, y_hi - mid_curve_h_top),
                g4!(x, y_hi + ovs).heading(Dir::L),
                g4!(x - mid_curve_w, y_hi - mid_curve_h_top),
                flat!(left1, y_hi - end_curve_h_top),
                curl!(left1, y + end_curve_h_top).aligned(Alignment::Right),
                // Midpoint
                g4!(x - mx, y - my).aligned(1. - m_aln),
                g4!(x, y).aligned(Alignment::Middle),
                g4!(x + mx, y + my).aligned(m_aln),
                // Bottom arc
                flat!(right, y - end_curve_h_bot).aligned(Alignment::Left),
                curl!(right, y_lo + end_curve_h_bot),
                g4!(x + mid_curve_w, y_lo + mid_curve_h_bot),
                g4!(x, y_lo - ovs).heading(Dir::L),
                g4!(x - mid_curve_w, y_lo + mid_curve_h_bot),
                flat!(left, y_lo + end_curve_h_bot),
                curl!(left, y - end_curve_h_bot).aligned(Alignment::Left),
            ])
            .into_outline()
    }
}

pub struct SShape<O = OCapShape> {
    pub o_shape: O,
}

impl SShape {
    pub const TOP_CIRCLE_FACT: f64 = 0.49;

    pub fn new(center: impl Into<Point2D>, radii: impl Into<Point2D>, ovs: f64) -> Self {
        Self {
            o_shape: OCapShape::new(center, radii, ovs),
        }
    }
}

impl IntoOutline for SShape {
    fn into_outline(self) -> Arc<OutlineExpr> {
        let o_shape = self.o_shape;
        let Point2D { x, y } = o_shape.center();
        let Point2D { x: rx, y: ry } = o_shape.radii();
        let ovs = o_shape.ovs();
        let mid_curve_w = o_shape.mid_curve_w();
        let mid_curve_h = o_shape.mid_curve_h();
        let end_curve_h = mix(o_shape.end_curve_h(), ry, 0.1);

        let top_fact = Self::TOP_CIRCLE_FACT;
        let top_ratio = top_fact / (1. - top_fact);
        let mid_curve_h_top = mid_curve_h * top_fact;
        let mid_curve_h_bot = mid_curve_h - mid_curve_h_top;
        let mid_curve_h_top = mid_curve_h_top * 1.75;
        let mid_curve_h_bot = mid_curve_h_bot * 1.25;
        let end_curve_h_top = end_curve_h * top_fact;
        let end_curve_h_bot = end_curve_h - end_curve_h_top;

        let left = o_shape.left();
        let right = o_shape.right();
        let left1 = mix(x - rx, x, top_ratio);
        let right1 = mix(x + rx, x, top_ratio);
        let y_hi = y + ry;
        let y_lo = y - ry;
        let y = mix(y_lo, y_hi, top_fact);

        let mx = x / 3.;
        let my = -y / 20.;
        let m_aln = 0.3;

        SpiroBuilder::open()
            .insts([
                // Top arc
                flat!(right1, y + end_curve_h_top).aligned(Alignment::Right),
                curl!(right1, y_hi - end_curve_h_top),
                g4!(x + mid_curve_w, y_hi - mid_curve_h_top),
                g4!(x, y_hi + ovs).heading(Dir::L),
                g4!(x - mid_curve_w, y_hi - mid_curve_h_top),
                flat!(left1, y_hi - end_curve_h_top),
                curl!(left1, y + end_curve_h_top).aligned(Alignment::Right),
                // Midpoint
                g4!(x - mx, y - my).aligned(1. - m_aln),
                g4!(x, y).aligned(Alignment::Middle),
                g4!(x + mx, y + my).aligned(m_aln),
                // Bottom arc
                flat!(right, y - end_curve_h_bot).aligned(Alignment::Left),
                curl!(right, y_lo + end_curve_h_bot),
                g4!(x + mid_curve_w, y_lo + mid_curve_h_bot),
                g4!(x, y_lo - ovs).heading(Dir::L),
                g4!(x - mid_curve_w, y_lo + mid_curve_h_bot),
                flat!(left, y_lo + end_curve_h_bot),
                curl!(left, y - end_curve_h_bot).aligned(Alignment::Left),
            ])
            .into_outline()
    }
}
