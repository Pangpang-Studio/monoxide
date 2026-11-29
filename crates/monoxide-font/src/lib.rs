//! This module contains the actual font definition.

mod design;
mod dir;
mod glyph;
mod math;
pub mod prelude;
mod settings;
mod shape;

use monoxide_script::ast::FontContext;

pub use crate::prelude::*;

pub struct InputContext {
    pub settings: FontParamSettings,
}

pub use design::{FontDesign, GlyphTrace};

/// Record the current glyph definitions. Keep the returned design to produce
/// multiple instances; recording again picks up edits in the live playground.
pub fn font_design() -> FontDesign {
    FontDesign::build()
}

pub fn make_font() -> FontContext {
    font_design().instantiate(make_font_params())
}

pub const fn make_font_params() -> FontParamSettings {
    let width = 0.5;
    let stroke_width = 0.144 * width;
    let cap_height = 0.7;
    let x_height = 0.75 * cap_height;

    FontParamSettings {
        width,
        cap_height,
        x_height,
        descender: -0.2,
        stroke_width,
        side_bearing: 0.125 * width,
        overshoot: 1. / 40.,
        dot_size: 2. * stroke_width,
    }
}
