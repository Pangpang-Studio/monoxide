use std::{cell::LazyCell, collections::BTreeMap};

use itertools::Itertools;
use kurbo::{ParamCurveArclen, PathSeg};

use crate::{
    CubicBezier,
    error::{Error, Result},
    spiro::{SpiroCurve, default_alignment, default_width_factor},
};

pub struct SolvedStrokeAttrs {
    /// Width factor relative to the default width of the stroke.
    pub width_factors: Vec<f64>,
    /// Represents the position of the control point within the normal, left=0,
    /// right=1. See [`StrokeAlignment`].
    pub alignments: Vec<f64>,
}

/// Determine the width factors and alignments for each point of the curve.
///
/// The reason why these two operations are merged into one is because we need
/// to calculate the length of each curve segments to do interpolation. Having
/// both calculations in one function allows us to avoid calculating the
/// length of the curve twice.
///
/// Additionally, in many cases, the attributes do not need to be interpolated
/// at all, so we can avoid the overhead of calculating the curve length
/// entirely.
pub fn solve_stroke_attrs(
    curve: &SpiroCurve,
    is_closed: bool,
    cubic: &CubicBezier,
    indices: &[usize],
) -> Result<SolvedStrokeAttrs> {
    // Lazy-evaluated curve length information.
    //
    // Calculating the curve length can be quite expensive, so we should avoid
    // doing it unless we actually need to interpolate the width factors or
    // alignments.
    //
    // The calculated length is for each segment of the spiro curve.
    let curve_lengths = LazyCell::new(|| calc_curve_lengths(curve, cubic, indices).unwrap());

    let width_factors = populate_with_interpolation(
        &curve.width_factors,
        curve.knot_count(),
        default_width_factor(),
        is_closed,
        &curve_lengths,
    )?;
    let alignments = populate_with_interpolation(
        &curve.alignment,
        curve.knot_count(),
        default_alignment(),
        is_closed,
        &curve_lengths,
    )?;

    Ok(SolvedStrokeAttrs {
        width_factors,
        alignments,
    })
}

fn calc_curve_lengths(
    curve: &SpiroCurve,
    cubic: &CubicBezier,
    indices: &[usize],
) -> Result<Vec<f64>> {
    let max_error = 0.001;
    let mut lengths = Vec::with_capacity(curve.knot_count());
    let arclen = |seg| PathSeg::from(cubic.segment(seg).unwrap()).arclen(max_error);
    for &[from, to] in indices.array_windows() {
        lengths.push((from..to).map(arclen).sum());
    }
    // last segment
    lengths.push(
        (indices.last().copied().unwrap_or(0)..cubic.segment_count())
            .map(arclen)
            .sum(),
    );
    if lengths.len() != curve.knot_count() {
        return Err(Error::internal("length calculation mismatch"));
    }
    Ok(lengths)
}

/// Given a map with indices and their corresponding values, this function
/// interpolates the values for every point in a curve of given length,
/// linearly, by the actual curve length of each segment.
//
// This function can be further generalized to support any type representing a
// real vector space, i.e. implementing `Add`, `Sub`, `Mul<f64>`.
fn populate_with_interpolation(
    map: &BTreeMap<usize, f64>,
    len: usize,
    default: f64,
    is_closed: bool,
    curve_lengths: &LazyCell<Vec<f64>, impl FnOnce() -> Vec<f64>>,
) -> Result<Vec<f64>> {
    if map.is_empty() {
        return Ok(vec![default; len]);
    }
    let mut res = vec![];
    res.reserve_exact(len);

    // 0..first_index
    let (&first_key, &first_val) = map.first_key_value().expect("checked for empty map");
    if is_closed {
        // Fill with placeholders; see actual filling in last_index
        res.extend(std::iter::repeat_n(0.0, first_key));
    } else {
        for _ in 0..first_key {
            res.push(first_val)
        }
    }

    // first_index..last_index
    // Only handles the start of each segment in the loop
    for ((&idx1, &width1), (&idx2, &width2)) in map.iter().tuple_windows() {
        debug_assert!(idx1 < idx2);
        if idx2 - idx1 == 1 {
            res.push(width1);
        } else if width1 == width2 {
            res.extend(std::iter::repeat_n(width1, idx2 - idx1))
        } else {
            LazyCell::force(curve_lengths);
            let lengths = &curve_lengths[idx1..idx2];
            let total_len: f64 = lengths.iter().copied().sum();
            let mut sum = 0.0;
            for l in lengths {
                res.push(width1 + (width2 - width1) * (sum / total_len));
                sum += l;
            }
        }
    }

    // last_index..
    let (&last_key, &last_val) = map.last_key_value().expect("checked for empty map");
    if is_closed {
        if first_key == 0 && last_key == len - 1 {
            res.push(last_val);
        } else if last_val == first_val {
            // If the last value is the same as the first value, we can just
            // fill the rest with that value.
            res.extend(std::iter::repeat_n(last_val, len - res.len()));
            for x in &mut res[..first_key] {
                *x = last_val;
            }
        } else {
            // This fills both last_index.. and 0..first_index
            let lengths_tail = &curve_lengths[last_key..];
            let lengths_head = &curve_lengths[..first_key];
            let total_len: f64 = lengths_tail.iter().chain(lengths_head).copied().sum();
            let mut sum = 0.0;
            for l in lengths_tail {
                res.push(last_val + (first_val - last_val) * (sum / total_len));
                sum += l;
            }
            for (idx, &l) in lengths_head.iter().enumerate() {
                res[idx] = last_val + (first_val - last_val) * (sum / total_len);
                sum += l;
            }
        }
    } else {
        for _ in last_key..len {
            res.push(last_val);
        }
    }

    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interpolate(map: &[(usize, f64)], lengths: Vec<f64>, is_closed: bool) -> Vec<f64> {
        let len = lengths.len();
        let lengths = LazyCell::new(move || lengths);
        let map = map.iter().copied().collect();
        populate_with_interpolation(&map, len, 0.5, is_closed, &lengths).unwrap()
    }

    #[test]
    fn interpolation_keeps_values_at_given_knots() {
        let res = interpolate(&[(0, 0.), (3, 1.)], vec![1.; 4], false);
        assert_eq!(res, [0., 1. / 3., 2. / 3., 1.]);
    }

    #[test]
    fn closed_interpolation_wraps_around() {
        let res = interpolate(&[(1, 0.), (3, 1.)], vec![1.; 4], true);
        assert_eq!(res, [0.5, 0., 0.5, 1.]);
    }
}
