//! Sample the source design and give all masters of each glyph one point
//! layout. Run tools/variable_font.py to package the result as an experimental
//! TTF.
mod layout;

use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufWriter, Write},
};

use anyhow::{Context, Result, ensure};
use linesweeper::{BinaryOp, FillRule, binary_op};
use monoxide_curves::CubicBezier;
use monoxide_font::{FontParamSettings, font_design, make_font_params};
use monoxide_script::{
    ast::OutlineExpr,
    eval::{self, SerializedGlyphKind},
};
use serde::Serialize;

const UPEM: u16 = 2048;

#[derive(Clone, Copy, Serialize)]
struct Location {
    wght: f64,
    wdth: f64,
    #[serde(rename = "XHGT")]
    x_height: f64,
}

impl Location {
    fn settings(self) -> FontParamSettings {
        let mut p = make_font_params();
        p.width *= self.wdth / 100.;
        p.side_bearing *= self.wdth / 100.;
        p.stroke_width *= 1. + (self.wght - 400.) / 500.;
        p.dot_size = 2. * p.stroke_width;
        p.x_height = self.x_height / 1000.;
        p
    }
}

#[derive(Serialize)]
struct Master {
    location: Location,
    advance: i32,
    x_height: i32,
    cap_height: i32,
    descender: i32,
}

impl Master {
    fn new(location: Location) -> Self {
        let p = location.settings();
        let units = |v: f64| (v * f64::from(UPEM)).round() as i32;
        Self {
            location,
            advance: units(p.width),
            x_height: units(p.x_height),
            cap_height: units(p.cap_height),
            descender: units(p.descender),
        }
    }
}

#[derive(Serialize)]
struct Design {
    upem: u16,
    masters: Vec<Master>,
    cmap: BTreeMap<char, usize>,
    // Indexed by glyph ID, then master index.
    glyphs: Vec<Vec<layout::Outline>>,
}

// In a variable TrueType font, union operands can keep their own contours.
// Normalize the fill of each operand before combining them by nonzero winding.
fn pieces<'a>(expr: &'a OutlineExpr, out: &mut Vec<&'a OutlineExpr>) {
    match expr {
        OutlineExpr::Bool(BinaryOp::Union, a, b) => {
            pieces(a, out);
            pieces(b, out);
        }
        _ => out.push(expr),
    }
}

fn layout_glyph(
    sources: &[eval::SerializedFontContext],
    id: usize,
) -> Result<Vec<layout::Outline>> {
    let mut masters = Vec::new();
    for source in sources {
        let SerializedGlyphKind::Simple(exprs) = &source.glyph_list[id].kind else {
            anyhow::bail!("compound glyph");
        };
        let mut operands = Vec::new();
        for expr in exprs {
            let mut leaves = Vec::new();
            pieces(expr, &mut leaves);
            let union = leaves.len() > 1;
            for leaf in leaves {
                let mut contours = Vec::new();
                eval::eval_outline(leaf, &mut contours, &mut ())?;
                if union {
                    let path = contours.iter().flat_map(CubicBezier::to_kurbo).collect();
                    contours = binary_op(
                        &path,
                        &kurbo::BezPath::new(),
                        FillRule::NonZero,
                        BinaryOp::Union,
                    )?
                    .contours()
                    .map(|c| CubicBezier::from_kurbo(&c.path.reverse_subpaths()))
                    .collect();
                }
                operands.push(contours);
            }
        }
        masters.push(operands);
    }
    let count = masters[0].len();
    ensure!(
        masters.iter().all(|m| m.len() == count),
        "source operand count changes"
    );
    let mut result = (0..masters.len()).map(|_| Vec::new()).collect::<Vec<_>>();
    for i in 0..count {
        let contours = masters.iter().map(|m| m[i].as_slice()).collect::<Vec<_>>();
        for (out, piece) in result.iter_mut().zip(layout::glyph(&contours)?) {
            out.extend(piece);
        }
    }
    Ok(result)
}

fn design() -> Result<Design> {
    let design = font_design();
    let mut masters = vec![];
    let mut locations = vec![];
    // Default first. Include mixed corners so the interpolator sees interactions.
    for wght in [400., 300., 500.] {
        for wdth in [100., 90., 110.] {
            for x_height in [525., 475., 575.] {
                let location = Location {
                    wght,
                    wdth,
                    x_height,
                };
                locations.push(location.settings());
                masters.push(Master::new(location));
            }
        }
    }
    let sources = design
        .instantiate_family(locations[0], &locations)?
        .iter()
        .map(eval::layout_glyphs)
        .collect::<Result<Vec<_>, _>>()?;
    let default = &sources[0];
    ensure!(
        sources
            .iter()
            .all(|s| s.cmap == default.cmap && s.glyph_list.len() == default.glyph_list.len()),
        "glyph mappings change across masters"
    );
    let glyphs = (0..default.glyph_list.len())
        .map(|id| {
            layout_glyph(&sources, id).with_context(|| {
                format!(
                    "laying out glyph {id} ({:?})",
                    default
                        .cmap
                        .iter()
                        .find(|(_, index)| **index == id)
                        .map(|(ch, _)| ch)
                )
            })
        })
        .collect::<Result<_>>()?;
    Ok(Design {
        upem: UPEM,
        masters,
        cmap: default.cmap.clone(),
        glyphs,
    })
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [output] => {
            let design = design()?;
            let mut file = BufWriter::new(File::create(output)?);
            serde_json::to_writer(&mut file, &design)?;
            file.flush()?;
        }
        // Independent reference using the ordinary single-design evaluator.
        [output, wght, wdth, x_height] => {
            let location = Location {
                wght: wght.parse()?,
                wdth: wdth.parse()?,
                x_height: x_height.parse()?,
            };
            let font = eval::eval(
                &font_design().instantiate(location.settings()),
                &eval::AuxiliarySettings {
                    point_per_em: UPEM,
                    font_name: "Monoxide Reference".into(),
                },
            )
            .context("evaluating reference font")?;
            font.writer().write(File::create(output)?)?;
        }
        _ => anyhow::bail!(
            "usage: variable OUTPUT.json  |  variable REFERENCE.ttf WEIGHT WIDTH_PERCENT XHEIGHT_PER_MILLE"
        ),
    }
    Ok(())
}
