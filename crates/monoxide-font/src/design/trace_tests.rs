use monoxide_curves::CubicBezier;
use monoxide_script::{ast, eval::eval_outline};

use super::*;
use crate::make_font_params;

fn expand(glyph: &ast::Glyph) -> Vec<CubicBezier> {
    let mut out = vec![];
    for outline in &glyph.outlines {
        eval_outline(outline, &mut out, &mut ()).unwrap();
    }
    out
}

// Compare the filled contours so a lost knot profile, cap, or union cannot
// pass just because its centerline matches.
#[test]
fn master_traces_replay_the_full_source_glyphs() {
    let master = make_font_params();
    let design = FontDesign::build();
    let mut second = master;
    second.x_height *= 1.06;
    second.stroke_width *= 1.08;
    let mut reused = 0;
    let mut retraced = 0;
    for (ch, glyph) in &design.glyphs {
        let trace = design.trace_glyph(*ch, master).unwrap().unwrap();
        for p in [master, second] {
            let actual = match trace.instantiate(p).unwrap() {
                Some(g) => {
                    if p.x_height == second.x_height {
                        reused += 1;
                    }
                    g
                }
                None => {
                    assert_eq!(p.x_height, second.x_height, "master failed for {ch}");
                    retraced += 1;
                    design
                        .trace_glyph(*ch, p)
                        .unwrap()
                        .unwrap()
                        .instantiate(p)
                        .unwrap()
                        .unwrap()
                }
            };
            let values = design.program.evaluate(p.values()).unwrap();
            assert_eq!(
                expand(&actual),
                expand(&glyph.at(&values)),
                "glyph {ch} at x-height {}",
                p.x_height
            );
        }
    }
    assert!(reused > 0 && retraced > 0);
    eprintln!("{reused} reused and {retraced} retraced at second location");
}
