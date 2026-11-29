use std::{ops::Range, sync::Arc};

use crate::{
    design::*,
    dir::{Alignment, Dir},
    math::mix,
};

pub fn w(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl, mid, stw, xh, ..
    } = cx.settings().view();

    let chevron = Chevron::new(sbl..mid, Scalar::ZERO..xh, 0.5, 0.75);
    Glyph::builder()
        .or_outlines(WShape::from(chevron).stroked(stw))
        .build()
}

pub fn w_cap(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        sbl,
        mid,
        stw,
        xh,
        cap,
        ..
    } = cx.settings().view();

    let chevron = Chevron::new(sbl..mid, Scalar::ZERO..cap, 0.5, xh / cap);
    Glyph::builder()
        .or_outlines(WShape::from(chevron).stroked(stw))
        .build()
}

pub struct WShape {
    pub chevron: Chevron,
    pub stw: Option<Scalar>,
}

impl WShape {
    pub fn stroked(mut self, stw: impl Into<Option<Scalar>>) -> Self {
        self.stw = stw.into();
        self
    }
}

impl From<Chevron> for WShape {
    fn from(chevron: Chevron) -> Self {
        Self { chevron, stw: None }
    }
}

impl IntoOutlines for WShape {
    type Outlines = [Arc<OutlineExpr>; 4];

    fn into_outlines(self) -> Self::Outlines {
        let mid = self.chevron.xr.end;

        let mut chevron = self.chevron.into_outlines();
        if let Some(stw) = self.stw {
            chevron = chevron.map(|it| it.stroked(stw));
        }

        let [c0, c1] = chevron;
        let xform = Affine2D::reflect((mid, 0.), (0., 1.));
        [
            c0.clone().transformed(xform.clone()),
            c1.clone().transformed(xform),
            c0,
            c1,
        ]
    }
}

/// A left-biased chevron shape to be used by the left part of w.
#[derive(Clone)]
pub struct Chevron {
    pub xr: Range<Scalar>,
    pub yr: Range<Scalar>,
    pub aln: f64,

    /// The relative height of the middle peak compared to the overall height.
    pub mih_scale: Scalar,
}

impl Chevron {
    pub const BOT_WIDTH_SCALE: f64 = 0.8;
    pub const MID_SCALE: f64 = 0.4;

    pub fn new(
        xr: Range<Scalar>,
        yr: Range<Scalar>,
        aln: f64,
        mih_scale: impl Into<Scalar>,
    ) -> Self {
        Self {
            xr,
            yr,
            aln,
            mih_scale: mih_scale.into(),
        }
    }
}

impl IntoOutlines for Chevron {
    type Outlines = [Arc<OutlineExpr>; 2];

    fn into_outlines(self) -> Self::Outlines {
        let Self {
            xr: Range {
                start: sbl,
                end: sbr,
            },
            yr: Range {
                start: bse,
                end: xh,
            },
            aln,
            mih_scale,
        } = self;

        let mid = mix(sbr, sbl, Self::MID_SCALE);
        let mih = mix(xh, bse, mih_scale);

        let bot = g4!(mid, bse)
            .heading(Dir::D)
            .aligned(aln)
            .width(Self::BOT_WIDTH_SCALE);

        let slash = SpiroBuilder::open().insts([
            bot.clone(),
            g4!(sbr, mih)
                .heading(Dir::U)
                .aligned(Alignment::Middle)
                .width(Self::BOT_WIDTH_SCALE),
        ]);

        let backslash =
            SpiroBuilder::open().insts([bot, g4!(sbl, xh).heading(Dir::U).aligned(aln).width(1.1)]);

        [slash, backslash].map(|it| it.into_outline())
    }
}
