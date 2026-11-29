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
/// Single instances can use the numerical evaluator. A family can share the
/// Spiro and fitted-edge expressions recorded at its master.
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
        self.trace(glyph, master).map(Some)
    }

    fn trace(
        &self,
        glyph: &Glyph,
        master: settings::FontParamSettings,
    ) -> Result<GlyphTrace, sirop::Error> {
        let (program, outlines) = self.program.extend_at(master.values(), || {
            glyph
                .outlines
                .iter()
                .map(|o| trace::TracedOutline::record(o))
                .collect::<Result<Vec<_>, _>>()
        });
        Ok(GlyphTrace {
            program,
            outlines: outlines?,
        })
    }

    /// Instantiate a family from one master. A changed solver or edge-fit
    /// decision retraces only the affected glyph at that location. Process
    /// one glyph at a time so only its expression programs need to be live.
    pub fn instantiate_family(
        &self,
        master: settings::FontParamSettings,
        locations: &[settings::FontParamSettings],
    ) -> monoxide_curves::error::Result<Vec<FontContext>> {
        if locations.is_empty() {
            return Ok(Vec::new());
        }
        let mut fonts: Vec<_> = locations
            .iter()
            .map(|&p| {
                let values = self
                    .program
                    .evaluate(p.values())
                    .expect("unguarded authored design");
                self.empty_font(p, &values)
            })
            .collect();
        for (ch, glyph) in &self.glyphs {
            let trace = self.trace(glyph, master)?;
            for (&location, font) in locations.iter().zip(&mut fonts) {
                let g = match trace.instantiate(location)? {
                    Some(g) => g,
                    None => self
                        .trace(glyph, location)?
                        .instantiate(location)?
                        .ok_or_else(|| {
                            monoxide_curves::error::Error::internal(
                                "fresh glyph trace rejected its master",
                            )
                        })?,
                };
                font.set_mapping(*ch, g);
            }
        }
        for font in &mut fonts {
            font.set_tofu();
        }
        Ok(fonts)
    }

    pub fn instantiate(&self, p: settings::FontParamSettings) -> FontContext {
        let values = self
            .program
            .evaluate(p.values())
            .expect("unguarded authored design");
        let mut font = self.empty_font(p, &values);
        for (ch, g) in &self.glyphs {
            font.set_mapping(*ch, g.at(&values));
        }
        font.set_tofu();
        font
    }

    fn empty_font(&self, p: settings::FontParamSettings, values: &[expr::Sample]) -> FontContext {
        let mut font = FontContext::new(p);
        let space = self.space.at(values);
        for &ch in glyph::WHITESPACES {
            font.set_mapping(ch, space.clone());
        }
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
