use std::{ops::Range, sync::Arc};

use crate::{
    design::*,
    dir::Alignment,
    glyph::c::CShape,
    shape::{Rect, Slash},
};

pub fn z(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        xh,
        ovs,
        stw,
        ..
    } = cx.settings().view();

    Glyph::builder()
        .or_outlines(ZShape::new(sbl..sbr, Scalar::ZERO..xh, ovs, stw))
        .build()
}

pub fn z_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        sbr,
        cap,
        ovs,
        stw,
        ..
    } = cx.settings().view();

    Glyph::builder()
        .or_outlines(ZShape::new(sbl..sbr, Scalar::ZERO..cap, ovs, stw))
        .build()
}

pub struct ZShape {
    pub c_shape: CShape,
    pub stw: Option<Scalar>,
}

impl ZShape {
    pub fn new(
        xr: Range<Scalar>,
        yr: Range<Scalar>,
        ovs: Scalar,
        stw: impl Into<Option<Scalar>>,
    ) -> Self {
        let (x, y) = (xr.start.midpoint(xr.end), yr.start.midpoint(yr.end));
        let (rx, ry) = (x - xr.start, y - yr.start);
        Self {
            c_shape: CShape::new((x, y), (rx, ry), ovs),
            stw: stw.into(),
        }
    }

    pub fn left(&self) -> Scalar {
        self.c_shape.left()
    }

    pub fn right(&self) -> Scalar {
        self.c_shape.right()
    }

    pub fn serif_len(&self) -> Scalar {
        self.c_shape.aperture_curve_h_lo()
    }
}

impl IntoOutlines for ZShape {
    type Outlines = [Arc<OutlineExpr>; 4];

    fn into_outlines(self) -> Self::Outlines {
        let (sbl, sbr) = (self.left(), self.right());

        let o_shape = &self.c_shape.o_shape;
        let (bot, top) = (
            o_shape.center.y - o_shape.radii.y,
            o_shape.center.y + o_shape.radii.y,
        );

        let stw = self.stw.unwrap_or_default();

        let serif =
            Rect::new((sbl, top - self.serif_len() - stw), (sbl, top)).aligned(Alignment::Left);
        let slash = Slash::new(sbl..sbr, (bot + stw)..(top - stw));
        let top_bar = Rect::new((sbl, top), (sbr, top)).aligned(Alignment::Left);
        let bottom_bar = Rect::new((sbl, bot), (sbr, bot)).aligned(Alignment::Right);

        let outlines = [
            serif.into_outline(),
            top_bar.into_outline(),
            slash.into_outline(),
            bottom_bar.into_outline(),
        ];
        match self.stw {
            Some(width) => outlines.map(|outline| outline.stroked(width)),
            None => outlines,
        }
    }
}
