use std::collections::BTreeMap;

use itertools::Itertools;

use crate::spiro::{SpiroCurve, default_alignment, default_width_factor};

pub struct SolvedStrokeAttrs {
    /// Width factor relative to the default width of the stroke.
    pub width_factors: Vec<f64>,
    /// Represents the position of the control point within the normal, left=0,
    /// right=1. See [`SpiroCurve::alignment`].
    pub alignments: Vec<f64>,
}

/// Interpolate the two profiles at authored knots. A single Spiro span can
/// cover several solved cubics, including the span across a closed seam.
pub(super) fn solve_stroke_attrs(
    curve: &SpiroCurve,
    is_closed: bool,
    indices: &[usize],
    segment_lengths: &[f64],
) -> SolvedStrokeAttrs {
    // Each entry measures the outgoing span of one authored knot. On an
    // open path the last knot is already at segment_lengths.len(), so its
    // span has length zero. On a closed path it extends to the seam.
    let span_lengths: Vec<f64> = indices
        .iter()
        .enumerate()
        .map(|(i, &start)| {
            let end = indices.get(i + 1).copied().unwrap_or(segment_lengths.len());
            segment_lengths[start..end].iter().sum()
        })
        .collect();

    let width_factors = populate_with_interpolation(
        &curve.width_factors,
        default_width_factor(),
        is_closed,
        &span_lengths,
        |a, b| a == b,
    );
    let alignments = populate_with_interpolation(
        &curve.alignment,
        default_alignment(),
        is_closed,
        &span_lengths,
        |a, b| a == b,
    );

    SolvedStrokeAttrs {
        width_factors,
        alignments,
    }
}

/// Given a map with indices and their corresponding values, this function
/// interpolates the values for every point in a curve of given length,
/// linearly, by the actual curve length of each segment.
pub fn populate_with_interpolation<S>(
    map: &BTreeMap<usize, S>,
    default: S,
    is_closed: bool,
    curve_lengths: &[S],
    equal: impl Fn(S, S) -> bool,
) -> Vec<S>
where
    S: Copy
        + From<f64>
        + std::iter::Sum
        + std::ops::AddAssign
        + std::ops::Add<Output = S>
        + std::ops::Sub<Output = S>
        + std::ops::Mul<Output = S>
        + std::ops::Div<Output = S>,
{
    let interpolate = |start: S, end: S, distance: S, length: S| {
        if equal(length, S::from(0.)) {
            start
        } else {
            start + (end - start) * (distance / length)
        }
    };
    let len = curve_lengths.len();
    if map.is_empty() {
        return vec![default; len];
    }
    let mut res = vec![];
    res.reserve_exact(len);

    // 0..first_index
    let (&first_key, &first_val) = map.first_key_value().expect("checked for empty map");
    if is_closed {
        // Fill with placeholders; see actual filling in last_index
        res.extend(std::iter::repeat_n(S::from(0.), first_key));
    } else {
        for _ in 0..first_key {
            res.push(first_val)
        }
    }

    // Each interval includes its first anchor. Sample before advancing by
    // the outgoing span's length so that anchor receives its authored value.
    for ((&idx1, &width1), (&idx2, &width2)) in map.iter().tuple_windows() {
        debug_assert!(idx1 < idx2);
        if idx2 - idx1 == 1 {
            res.push(width1);
        } else if equal(width1, width2) {
            res.extend(std::iter::repeat_n(width1, idx2 - idx1))
        } else {
            let lengths = &curve_lengths[idx1..idx2];
            let total_len: S = lengths.iter().copied().sum();
            let mut sum = S::from(0.);
            for l in lengths {
                res.push(interpolate(width1, width2, sum, total_len));
                sum += *l;
            }
        }
    }

    // last_index..
    let (&last_key, &last_val) = map.last_key_value().expect("checked for empty map");
    if is_closed {
        if first_key == 0 && last_key == len - 1 {
            res.push(last_val);
        } else if equal(last_val, first_val) {
            // If the last value is the same as the first value, we can just
            // fill the rest with that value.
            res.extend(std::iter::repeat_n(last_val, len - res.len()));
            for x in &mut res[..first_key] {
                *x = last_val;
            }
        } else {
            // The last and first anchors bound one interval across the seam.
            // Carry the distance from the tail into the head so the profile
            // is continuous when it passes knot zero.
            let lengths_tail = &curve_lengths[last_key..];
            let lengths_head = &curve_lengths[..first_key];
            let total_len: S = lengths_tail.iter().chain(lengths_head).copied().sum();
            let mut sum = S::from(0.);
            for l in lengths_tail {
                res.push(interpolate(last_val, first_val, sum, total_len));
                sum += *l;
            }
            for (idx, &l) in lengths_head.iter().enumerate() {
                res[idx] = interpolate(last_val, first_val, sum, total_len);
                sum += l;
            }
        }
    } else {
        for _ in last_key..len {
            res.push(last_val);
        }
    }

    res
}

#[cfg(test)]
mod tests {
    use super::*;

    // Sampling after advancing the length used to overwrite the authored anchor.
    #[test]
    fn sparse_anchors_use_distance_at_the_knot() {
        let anchors = BTreeMap::from([(1, 0.25), (3, 1.25)]);
        let lengths = [1., 2., 6., 3.];
        let sample =
            |closed| populate_with_interpolation(&anchors, 0.5, closed, &lengths, |a, b| a == b);
        assert_eq!(sample(false), [0.25, 0.25, 0.5, 1.25]);
        assert_eq!(sample(true), [0.5, 0.25, 0.5, 1.25]);
    }
}
