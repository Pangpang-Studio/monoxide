use std::collections::BTreeMap;

use itertools::Itertools;

/// Fill unmarked knots by distance before computing the Hermite slopes.
/// Open ends hold the nearest value. A closed path has one extra interval
/// from its last anchor back to its first.
pub(super) fn knot_values(
    anchors: &BTreeMap<usize, f64>,
    len: usize,
    default: f64,
    closed: bool,
    lengths: &[f64],
) -> Vec<f64> {
    let Some((&first, &value)) = anchors.first_key_value() else {
        return vec![default; len];
    };
    let mut values = vec![value; len];
    let wrap = closed.then_some((first + len, value));
    let intervals = anchors.iter().map(|(&i, &v)| (i, v)).chain(wrap);
    for ((start, a), (end, b)) in intervals.tuple_windows() {
        let total: f64 = (start..end).map(|i| lengths[i % len]).sum();
        let mut distance = 0.;
        for i in start..end {
            let t = if total > 0. { distance / total } else { 0. };
            values[i % len] = a + (b - a) * t;
            distance += lengths[i % len];
        }
    }
    if !closed {
        let (&last, &value) = anchors.last_key_value().unwrap();
        values[last..].fill(value);
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interpolate(map: &[(usize, f64)], lengths: Vec<f64>, is_closed: bool) -> Vec<f64> {
        let len = lengths.len();
        let map = map.iter().copied().collect();
        knot_values(&map, len, 0.5, is_closed, &lengths)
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
