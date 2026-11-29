mod edge;
mod expr;
mod knots;
mod outline;
mod trace;
pub(crate) use expr::{Point2D, Position, Scalar, Vector};
pub(crate) use knots::*;
use monoxide_script::ast::FontContext;
pub(crate) use outline::*;
pub use trace::GlyphTrace;

use crate::{glyph, settings};
pub(crate) type FontParamSettings = settings::FontParamSettings<Scalar>;
pub(crate) type FontParamSettingsView = settings::FontParamSettingsView<Scalar>;

pub(crate) struct InputContext {
    pub settings: FontParamSettings,
}
impl InputContext {
    pub fn settings(&self) -> &FontParamSettings {
        &self.settings
    }
}

/// The authored Monoxide outlines, recorded once and reusable at any settings.
/// Instantiation evaluates design arithmetic before invoking the ordinary
/// numeric Spiro, Bézier, stroke and boolean machinery.
pub struct FontDesign {
    program: expr::Program,
    glyphs: Vec<(char, Glyph)>,
    space: Glyph,
}
impl FontDesign {
    pub(crate) fn build() -> Self {
        let (program, (glyphs, space)) = expr::Program::record(|| {
            let cx = InputContext {
                settings: settings::FontParamSettings::from_values(std::array::from_fn(
                    Scalar::input,
                )),
            };
            (
                glyph::GLYPH_FNS
                    .iter()
                    .map(|&(ch, build)| (ch, build(&cx)))
                    .collect(),
                glyph::space(&cx),
            )
        });
        Self {
            program,
            glyphs,
            space,
        }
    }

    /// Record the Spiro solve and cubic controls of one glyph at a master.
    /// Missing characters return `None`; whitespace has an empty trace.
    pub fn trace_glyph(
        &self,
        ch: char,
        master: settings::FontParamSettings,
    ) -> Result<Option<GlyphTrace>, sirop::Error> {
        let glyph = if glyph::WHITESPACES.contains(&ch) {
            &self.space
        } else if let Some((_, glyph)) = self.glyphs.iter().find(|(c, _)| *c == ch) {
            glyph
        } else {
            return Ok(None);
        };
        let (program, outlines) = self.program.extend_at(master.values(), || {
            glyph
                .outlines
                .iter()
                .map(|o| trace::TracedOutline::record(o))
                .collect::<Result<Vec<_>, _>>()
        });
        Ok(Some(GlyphTrace {
            program,
            outlines: outlines?,
        }))
    }

    pub fn instantiate(&self, p: settings::FontParamSettings) -> FontContext {
        let values = self
            .program
            .evaluate(p.values())
            .expect("unguarded authored design");
        let mut font = FontContext::new(p);
        let space = self.space.at(&values);
        for &ch in glyph::WHITESPACES {
            font.set_mapping(ch, space.clone());
        }
        for (ch, g) in &self.glyphs {
            font.set_mapping(*ch, g.at(&values));
        }
        font.set_tofu();
        font
    }

    #[cfg(test)]
    pub(crate) fn default_glyphs(
        &self,
    ) -> impl Iterator<Item = (char, monoxide_script::ast::Glyph)> + '_ {
        let values = self
            .program
            .evaluate(crate::make_font_params().values())
            .expect("unguarded authored design");
        self.glyphs.iter().map(move |(ch, g)| (*ch, g.at(&values)))
    }
}

#[cfg(test)]
mod trace_tests;
