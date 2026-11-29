//! One error-driven bisection, with a common split axis for the font and a
//! separate decision for each glyph on either side of Regular.
use std::{array, collections::BTreeMap};

use anyhow::{Context, Result, ensure};

use super::{
    Design, Location, Master, UPEM, eval, eval_operands, higher_order,
    layout::{Outline, TtPoint},
    layout_glyph,
    taylor::Taylor2,
};

// RMS displacement of corresponding outline points, in font units.
const TOLERANCE: f64 = 2.;
type Key = [i8; 3]; // Half-range units: -2 and +2 are axis endpoints.

// Compare the global Taylor error at a node with its error on the central
// plane. This attributes interactions to axes along which the error changes.
fn scores(grid: &[Key], actual: &[Outline], predicted: &[Outline]) -> [[f64; 2]; 3] {
    let mut peaks = [[0_f64; 2]; 3];
    for (i, node) in grid.iter().enumerate() {
        for axis in 0..3 {
            if node[axis] == 0 {
                continue;
            }
            let mut middle = *node;
            middle[axis] = 0;
            let j = grid.iter().position(|p| *p == middle).unwrap();
            let (mut change, mut error, mut count) = (0., 0., 0);
            for (ci, contour) in actual[i].iter().enumerate() {
                for (pi, p) in contour.iter().enumerate() {
                    let r = p.position - predicted[i][ci][pi].position;
                    let r0 = actual[j][ci][pi].position - predicted[j][ci][pi].position;
                    change += (r - r0).hypot2();
                    error += r.hypot2();
                    count += 1;
                }
            }
            if count > 0 {
                let side = usize::from(node[axis] > 0);
                // Require both a bad prediction and a change along this
                // axis, so an insensitive axis cannot win from error alone.
                let rms = (change.min(error) / f64::from(count)).sqrt();
                peaks[axis][side] = peaks[axis][side].max(rms);
            }
        }
    }
    peaks
}

fn normalized(p: Key) -> [f64; 3] {
    p.map(|i| f64::from(i) * 0.5)
}

fn predict(
    keys: &[Key],
    outlines: &[Outline],
    outputs: &[Key],
    axis: usize,
    refine: [bool; 2],
    model: Model,
) -> (Vec<Outline>, [usize; 2]) {
    let lookup: BTreeMap<_, _> = keys.iter().copied().zip(outlines).collect();
    let default = lookup[&[0; 3]];
    let mut result = vec![default.clone(); outputs.len()];
    let mut counts = [0; 2];
    let stencils: [_; 2] = array::from_fn(|side| {
        (refine[side] && model.degree > 2).then(|| {
            higher_order::Stencil::new(model.degree, |offset| {
                let mut key = offset.map(|x| 2 * x);
                key[axis] = [-1, 1][side] + offset[axis];
                keys.iter().position(|p| *p == key).unwrap()
            })
        })
    });
    for (ci, contour) in default.iter().enumerate() {
        for (pi, point) in contour.iter().enumerate() {
            let fit = |center: i8| {
                Taylor2::fit(|offset| {
                    let mut key = offset.map(|x| 2 * x);
                    if center != 0 {
                        key[axis] = center + offset[axis];
                    }
                    lookup[&key][ci][pi].position
                })
            };
            let root = fit(0);
            let local: [_; 2] = array::from_fn(|side| refine[side].then(|| fit([-1, 1][side])));
            let corrections = stencils.each_ref().map(|s| {
                s.as_ref().map(|s| {
                    let terms = s.fit(outlines, ci, pi, model.budget);
                    counts[0] += terms.retained();
                    counts[1] += terms.dropped;
                    terms
                })
            });
            for (outline, &key) in result.iter_mut().zip(outputs) {
                let x = normalized(key);
                let a = x[axis];
                let side = usize::from(a > 0.);
                let mut pos = root.eval(x);
                if a != 0.
                    && let Some(q) = &local[side]
                {
                    // On the split plane, both halves must reproduce the same
                    // root quadratic. Fade this offset to zero at the outer edge.
                    let sign = a.signum();
                    let mut u = x;
                    u[axis] = 2. * a - sign;
                    let mut seam = x;
                    seam[axis] = 0.;
                    let mut local_seam = u;
                    local_seam[axis] = -sign;
                    pos = q.eval(u) + (root.eval(seam) - q.eval(local_seam)) * (1. - a.abs());
                    if let Some(terms) = &corrections[side] {
                        pos += terms.eval(u, axis, a);
                    }
                }
                outline[ci][pi] = TtPoint::new(pos, point.on_curve);
            }
        }
    }
    (result, counts)
}

#[derive(Clone, Copy)]
pub(super) struct Model {
    pub degree: u8,
    pub budget: f64,
}

pub fn design(grid: &[Key], model: Model) -> Result<Design> {
    let coarse: Vec<_> = grid.iter().map(|p| p.map(|i| 2 * i)).collect();
    let contexts = |keys: &[Key]| {
        keys.iter()
            .map(|&p| eval::layout_glyphs(&Location::normalized(normalized(p)).font()))
            .collect::<Result<Vec<_>, _>>()
    };
    let sources = contexts(&coarse)?;
    let default = &sources[0];
    let compatible = |s: &eval::SerializedFontContext| {
        s.cmap == default.cmap && s.glyph_list.len() == default.glyph_list.len()
    };
    ensure!(
        sources.iter().all(compatible),
        "glyph mappings change across coarse nodes"
    );
    let mut counts = [0; 2];
    let mut totals = [0.; 3];
    let mut glyphs = Vec::new();
    for id in 0..default.glyph_list.len() {
        let operands = sources
            .iter()
            .map(|s| eval_operands(s, id))
            .collect::<Result<Vec<_>>>()?;
        let actual =
            layout_glyph(&operands).with_context(|| format!("coarse layout of glyph {id}"))?;
        let global = predict(&coarse, &actual, &coarse, 0, [false; 2], model).0;
        let err = scores(grid, &actual, &global);
        for (total, sides) in totals.iter_mut().zip(err) {
            *total += sides
                .into_iter()
                .filter(|v| *v > TOLERANCE)
                .map(|v| v * v)
                .sum::<f64>();
        }
        glyphs.push((operands, actual, err));
    }
    let axis = (0..3)
        .max_by(|&a, &b| totals[a].total_cmp(&totals[b]))
        .unwrap();
    let mut keys = coarse.clone();
    let mut extra = vec![];
    for (side, sign) in [-1, 1].into_iter().enumerate() {
        if glyphs.iter().any(|(_, _, err)| err[axis][side] > TOLERANCE) {
            extra.extend(coarse.iter().filter(|p| p[axis] == 0).map(|&p| {
                let mut q = p;
                q[axis] = sign;
                q
            }));
        }
    }
    keys.extend_from_slice(&extra);
    let added = contexts(&extra)?;
    ensure!(
        added.iter().all(compatible),
        "glyph mappings change across refinement nodes"
    );
    let mut refined = [0; 2];
    let mut added_evaluations = 0;
    let mut result = Vec::new();
    for (id, (mut operands, actual, err)) in glyphs.into_iter().enumerate() {
        let flags = err[axis].map(|v| v > TOLERANCE);
        if !flags.contains(&true) {
            result.push(predict(&coarse, &actual, &keys, axis, flags, model).0);
            continue;
        }
        let mut locations = coarse.clone();
        for (&key, s) in extra.iter().zip(&added) {
            if flags[usize::from(key[axis] > 0)] {
                operands.push(eval_operands(s, id)?);
                locations.push(key);
                added_evaluations += 1;
            }
        }
        let outlines =
            layout_glyph(&operands).with_context(|| format!("refined layout of glyph {id}"))?;
        let (shapes, [kept, dropped]) = predict(&locations, &outlines, &keys, axis, flags, model);
        result.push(shapes);
        counts[0] += kept;
        counts[1] += dropped;
        for (count, flag) in refined.iter_mut().zip(flags) {
            *count += usize::from(flag);
        }
    }
    eprintln!(
        "Split {} (negative/positive halves: {}/{} glyphs); {} locations, {} glyph evaluations",
        ["wght", "wdth", "XHGT"][axis],
        refined[0],
        refined[1],
        keys.len(),
        coarse.len() * result.len() + added_evaluations
    );
    if model.degree > 2 {
        eprintln!(
            "Degree {}: {} retained and {} discarded high-order point terms",
            model.degree, counts[0], counts[1]
        );
    }
    Ok(Design {
        upem: UPEM,
        masters: keys
            .iter()
            .map(|&p| Master::new(Location::normalized(normalized(p))))
            .collect(),
        cmap: default.cmap.clone(),
        glyphs: result,
    })
}

#[cfg(test)]
mod tests {
    use kurbo::Point;

    use super::*;

    #[test]
    fn local_fit_joins_root_and_only_changes_the_selected_half() {
        // The global quadratic misses w²*d, while a quadratic around w=0.5
        // captures part of it. Include a sloped split plane to check the join.
        let mut keys = Vec::new();
        let mut shapes = Vec::new();
        for w in [-2, 0, 1, 2] {
            for d in [-2, 0, 2] {
                for h in [-2, 0, 2] {
                    let key = [w, d, h];
                    let [w, d, h] = normalized(key);
                    let p = Point::new(10. + d + h + w * w * d, w * w + d * h);
                    shapes.push(vec![vec![TtPoint::new(p, true)]]);
                    keys.push(key);
                }
            }
        }
        let output = [[-2, 2, 2], [0, 2, 2], [1, 2, 2], [2, 2, 2]];
        let fitted = predict(
            &keys,
            &shapes,
            &output,
            0,
            [false, true],
            Model {
                degree: 2,
                budget: 0.,
            },
        )
        .0;
        for ((outline, key), correction) in fitted.iter().zip(output).zip([0., 0., 0.375, 0.75]) {
            let [w, _, _] = normalized(key);
            assert!(
                outline[0][0]
                    .position
                    .distance(Point::new(12. + correction, 1. + w * w))
                    < 1e-10
            );
        }
    }
}
