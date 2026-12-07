//! Adaptive isolation of the zeros of a smooth function on an interval.

use std::{cmp::Ordering, mem, ops::Range};

use kurbo::common::solve_itp;

/// The interval is first cut into this many cells.
const CELLS: usize = 8;

/// A zero of a sampled function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Root {
    pub t: f64,
    /// Whether `t` is accurate up to rounding errors, as opposed to only up to
    /// the resolution of the subdivision.
    pub accurate: bool,
}

/// A sample of a variable `t` and the value `v` of a function at that point.
#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    v: f64,
}

/// Sorts `roots` and merges those that are within `gap` of each other, keeping
/// the accurate one.
pub fn merge(mut roots: Vec<Root>, range_len: f64) -> Vec<Root> {
    // Roots closer than this are considered the same root.
    let gap = range_len * 1e-5;
    roots.sort_by(|a, b| a.t.total_cmp(&b.t));

    let mut merged = Vec::<Root>::with_capacity(roots.len());
    for &root in &*roots {
        match merged.last_mut() {
            Some(prev) if root.t - prev.t <= gap => {
                if root.accurate && !prev.accurate {
                    *prev = root;
                }
            }
            _ => merged.push(root),
        }
    }
    merged
}

/// A scanner that samples a function and looks for roots.
pub struct Scan<G> {
    /// The function to scan.
    g: G,
    /// The tolerance for reporting a root.
    tol: f64,
    /// The roots found so far.
    roots: Vec<Root>,
}

impl<G> Scan<G> {
    pub fn new(g: G, tol: f64) -> Self {
        Self {
            g,
            tol,
            roots: vec![],
        }
    }
}

impl<G: FnMut(f64) -> f64> Scan<G> {
    /// Finds the zeros of `self.g` on `range`, in increasing order.
    ///
    /// Three kinds of zeros are reported:
    ///
    /// - Sign changes, which are refined by a bracketing solver.
    /// - Samples where `|g| <= tol`, including exact zeros.
    /// - Zeros where `g` touches zero without changing sign, which are located
    ///   only up to the resolution of the subdivision.
    ///
    /// A function that is within `tol` of zero over a whole stretch has no
    /// isolated zeros there, and none are reported.
    ///
    /// The function is sampled on a coarse grid. Cells are only subdivided when
    /// their samples suggest that a root may hide in them.
    pub fn find(&mut self, range: Range<f64>) -> Vec<Root> {
        let range_len = range.end - range.start;
        if range_len.partial_cmp(&0.) != Some(Ordering::Greater) {
            return vec![];
        }

        let mut prev = self.sample(range.start);
        let step_len = range_len / CELLS as f64;
        for i in 1..=CELLS {
            let t = match i {
                CELLS => range.end,
                _ => range.start + i as f64 * step_len,
            };
            let next = self.sample(t);
            self.cell(prev, next, 0);
            prev = next;
        }
        merge(mem::take(&mut self.roots), range_len)
    }

    /// Looks for roots in the cell `[lo, hi]`.
    fn cell(&mut self, lo: Sample, hi: Sample, depth: u32) {
        let mid = self.sample(lo.t.midpoint(hi.t));
        let samples = [lo, mid, hi];
        let zeros = samples.map(|s| s.v.abs() <= self.tol);
        if zeros == [true; _] {
            return;
        }
        for (z, Sample { t, v }) in zeros.into_iter().zip(samples) {
            if z {
                let accurate = v == 0.;
                self.roots.push(Root { t, accurate });
            }
        }

        // From this depth on, the cell is considered narrow enough that we can
        // stop looking for roots without sign changes.
        let narrow = depth >= 16;

        let flips = |a: Sample, b: Sample| a.v * b.v < 0.;
        match (flips(lo, mid), flips(mid, hi)) {
            // No sign change: there may still be a pair of roots, or a root
            // touching zero, hidden between the samples.
            (false, false) if narrow || zeros.contains(&true) || !dips(&samples) => return,
            (false, false) => (),
            // A single crossing.
            _ if flips(lo, hi) && (mid.v - lo.v) * (hi.v - mid.v) >= 0. => {
                self.refine(lo, hi);
                return;
            }
            (f_lm, f_mh) if narrow => {
                if f_lm {
                    self.refine(lo, mid);
                }
                if f_mh {
                    self.refine(mid, hi);
                }
                return;
            }
            _ => (),
        }

        self.cell(lo, mid, depth + 1);
        self.cell(mid, hi, depth + 1);
    }

    /// Solves for the root in a bracket with a sign change.
    fn refine(&mut self, lo: Sample, hi: Sample) {
        /// The accuracy of a bracketed root, relative to the width of its
        /// bracket.
        const SOLVER_EPS_REL: f64 = 1e-13;

        let flip = if lo.v < 0. { 1. } else { -1. };
        let width = hi.t - lo.t;
        let t = solve_itp(
            |t| flip * (self.g)(t),
            lo.t,
            hi.t,
            width * SOLVER_EPS_REL,
            1,
            0.2 / width,
            flip * lo.v,
            flip * hi.v,
        );
        self.roots.push(Root { t, accurate: true });
    }

    fn sample(&mut self, t: f64) -> Sample {
        Sample { t, v: (self.g)(t) }
    }
}

/// Whether the parabola through three equally spaced samples of the same sign
/// has its bottom between the outer ones, and close enough to zero to suspect
/// that the function reaches it.
fn dips(samples: &[Sample; 3]) -> bool {
    let [a, b, c] = samples.map(|s| s.v.abs());
    let curvature = c.midpoint(a) - b;
    if curvature <= 0. {
        return false;
    }

    // Measured in half cells from the middle sample.
    let slope = c.midpoint(-a);
    if (slope / (2. * curvature)).abs() >= 1. {
        return false;
    }

    // A valley of `|g|` is worth a closer look when its estimated bottom is at
    // most some fraction of the samples around it.
    b - slope * slope / (4. * curvature) <= a.max(b).max(c) / 10.
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots(g: impl FnMut(f64) -> f64) -> Vec<Root> {
        Scan::new(g, 1e-9).find(0.0..1.)
    }

    #[test]
    fn sign_change_is_refined() {
        let [root] = roots(|t| t * t - 0.2)[..] else {
            panic!("expected a single root");
        };
        assert!(root.accurate);
        assert!((root.t - 0.2f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn exact_sample_root_is_found() {
        // 0.5 is a grid point, so `g` is exactly zero there.
        let [root] = roots(|t| t - 0.5)[..] else {
            panic!("expected a single root");
        };
        assert_eq!(
            root,
            Root {
                t: 0.5,
                accurate: true
            }
        );
    }

    #[test]
    fn root_without_sign_change_is_found() {
        let [root] = roots(|t| (t - 0.3).powi(2))[..] else {
            panic!("expected a single root");
        };
        assert!((root.t - 0.3).abs() < 1e-4, "{}", root.t);
    }

    #[test]
    fn pair_of_close_roots_between_samples_is_found() {
        // Both roots lie within one cell, and `g` has the same sign at all
        // the initial samples.
        let found = roots(|t| (t - 0.40).powi(2) - 1e-4);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!((found[0].t - 0.39).abs() < 1e-9);
        assert!((found[1].t - 0.41).abs() < 1e-9);
    }

    #[test]
    fn dense_roots_are_all_found() {
        let found = roots(|t| (t - 0.30) * (t - 0.34) * (t - 0.38));
        assert_eq!(found.len(), 3, "{found:?}");
        for (root, want) in found.iter().zip([0.30, 0.34, 0.38]) {
            assert!((root.t - want).abs() < 1e-12, "{root:?}");
        }
    }

    #[test]
    fn near_miss_and_flat_zero_have_no_roots() {
        assert!(roots(|t| 0.01 + (t - 0.4).powi(2)).is_empty());
        assert!(roots(|_| 0.).is_empty());
    }
}
