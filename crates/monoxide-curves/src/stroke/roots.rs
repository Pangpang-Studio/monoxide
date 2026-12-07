//! Adaptive isolation of the zeros of a smooth function on an interval.

use std::ops::Range;

use kurbo::common::solve_itp;

/// The interval is first cut into this many cells.
const CELLS: usize = 8;
/// A cell that may hide a root is halved at most this many times.
const MAX_SPLITS: u32 = 16;
/// A valley of `|g|` is worth a closer look when its estimated bottom is at
/// most this fraction of the samples around it.
const DIP_REL: f64 = 0.1;
/// The accuracy of a bracketed root, relative to the width of its bracket.
const SOLVER_EPS_REL: f64 = 1e-13;
/// Roots closer than this, relative to the interval, are the same root.
pub const MERGE_REL: f64 = 1e-5;

/// A zero of a sampled function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Root {
    pub t: f64,
    /// Whether `t` is accurate up to rounding errors, as opposed to only up to
    /// the resolution of the subdivision.
    pub accurate: bool,
}

#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    v: f64,
}

/// Finds the zeros of `g` on `range`, in increasing order.
///
/// Three kinds of zeros are reported:
///
/// - sign changes, which are refined by a bracketing solver;
/// - samples where `|g| <= tol`, including exact zeros;
/// - zeros where `g` touches zero without changing sign, which are located
///   only up to the resolution of the subdivision.
///
/// A function that is within `tol` of zero over a whole stretch has no isolated
/// zeros there, and none are reported.
///
/// The function is sampled on a coarse grid. Cells are only subdivided when
/// their samples suggest that a root may hide in them.
pub fn find_roots(g: impl FnMut(f64) -> f64, range: Range<f64>, tol: f64) -> Vec<Root> {
    let len = range.end - range.start;
    if len.is_nan() || len <= 0. {
        return Vec::new();
    }

    let mut scan = Scan {
        g,
        tol,
        roots: Vec::new(),
    };
    let mut prev = scan.sample(range.start);
    for i in 1..=CELLS {
        let t = match i {
            CELLS => range.end,
            _ => range.start + len * (i as f64 / CELLS as f64),
        };
        let next = scan.sample(t);
        scan.cell(prev, next, 0);
        prev = next;
    }

    let mut roots = scan.roots;
    merge_roots(&mut roots, len * MERGE_REL);
    roots
}

/// Sorts `roots` and merges those that are within `gap` of each other, keeping
/// the accurate one.
pub fn merge_roots(roots: &mut Vec<Root>, gap: f64) {
    roots.sort_by(|a, b| a.t.total_cmp(&b.t));

    let mut merged: Vec<Root> = Vec::with_capacity(roots.len());
    for &root in roots.iter() {
        match merged.last_mut() {
            Some(prev) if root.t - prev.t <= gap => {
                if root.accurate && !prev.accurate {
                    *prev = root;
                }
            }
            _ => merged.push(root),
        }
    }
    *roots = merged;
}

struct Scan<G> {
    g: G,
    tol: f64,
    roots: Vec<Root>,
}

impl<G: FnMut(f64) -> f64> Scan<G> {
    fn sample(&mut self, t: f64) -> Sample {
        Sample { t, v: (self.g)(t) }
    }

    /// Looks for roots in the cell `[lo, hi]`.
    fn cell(&mut self, lo: Sample, hi: Sample, depth: u32) {
        let mid = self.sample(lo.t.midpoint(hi.t));
        let samples = [lo, mid, hi];
        let zeros = samples.map(|s| s.v.abs() <= self.tol);
        if zeros.iter().all(|&z| z) {
            return;
        }
        for (s, _) in samples.iter().zip(zeros).filter(|&(_, z)| z) {
            self.roots.push(Root {
                t: s.t,
                accurate: s.v == 0.,
            });
        }

        let flips = |a: Sample, b: Sample| a.v * b.v < 0.;
        let narrow = depth >= MAX_SPLITS;
        match (flips(lo, mid), flips(mid, hi)) {
            // No sign change: there may still be a pair of roots, or a root
            // touching zero, hidden between the samples.
            (false, false) => {
                if narrow || zeros.contains(&true) || !dips(&samples) {
                    return;
                }
            }
            // A single crossing.
            _ if flips(lo, hi) && (mid.v - lo.v) * (hi.v - mid.v) >= 0. => {
                self.refine(lo, hi);
                return;
            }
            _ if narrow => {
                if flips(lo, mid) {
                    self.refine(lo, mid);
                }
                if flips(mid, hi) {
                    self.refine(mid, hi);
                }
                return;
            }
            _ => {}
        }

        self.cell(lo, mid, depth + 1);
        self.cell(mid, hi, depth + 1);
    }

    /// Solves for the root in a bracket with a sign change.
    fn refine(&mut self, lo: Sample, hi: Sample) {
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
}

/// Whether the parabola through three equally spaced samples of the same sign
/// has its bottom between the outer ones, and close enough to zero to suspect
/// that the function reaches it.
fn dips(samples: &[Sample; 3]) -> bool {
    let [a, b, c] = samples.map(|s| s.v.abs());
    let curvature = (a + c) / 2. - b;
    let slope = (c - a) / 2.;
    if curvature <= 0. {
        return false;
    }

    // Measured in half cells from the middle sample.
    let vertex = -slope / (2. * curvature);
    if vertex.abs() >= 1. {
        return false;
    }
    b - slope * slope / (4. * curvature) <= DIP_REL * a.max(b).max(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots(g: impl FnMut(f64) -> f64) -> Vec<Root> {
        find_roots(g, 0.0..1.0, 1e-9)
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
