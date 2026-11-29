//! This module contains the actual font definition.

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

impl InputContext {
    fn settings(&self) -> &FontParamSettings {
        &self.settings
    }
}

pub fn make_font() -> FontContext {
    make_font_with_params(make_font_params())
}

/// Build the glyph definitions with the given design parameters.
pub fn make_font_with_params(settings: FontParamSettings) -> FontContext {
    let cx = InputContext { settings };

    let mut fcx = FontContext::new(cx.settings.clone());

    let space = glyph::space(&cx);
    for &ch in glyph::WHITESPACES {
        fcx.set_mapping(ch, space.clone());
    }

    for &(ch, gl) in glyph::GLYPH_FNS {
        fcx.set_mapping(ch, gl(&cx));
    }

    fcx.set_tofu();
    fcx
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
