//! Mixed terms above total degree two that are identifiable on a 3 × 3 × 3
//! stencil. All coefficients use the normalized coordinates of one local half.
use kurbo::Vec2;

use super::layout::Outline;

type Powers = [u8; 3];

// Rows extract the constant, linear, and quadratic coefficients from samples
// at -1, 0, and +1. Their tensor product extracts one mixed monomial.
const WEIGHTS: [[f64; 3]; 3] = [[0., 1., 0.], [-0.5, 0., 0.5], [0.5, -1., 0.5]];

pub(super) struct Stencil {
    terms: Vec<(Powers, Vec<(usize, f64)>)>,
}

impl Stencil {
    pub fn new(degree: u8, index: impl Fn([i8; 3]) -> usize) -> Self {
        let mut terms = Vec::new();
        for w in 0..=2 {
            for d in 0..=2 {
                for h in 0..=2 {
                    let powers = [w, d, h];
                    if !(3..=degree).contains(&(w + d + h)) {
                        continue;
                    }
                    let mut weights = Vec::new();
                    for (i, wx) in WEIGHTS[w as usize].into_iter().enumerate() {
                        for (j, wy) in WEIGHTS[d as usize].into_iter().enumerate() {
                            for (k, wz) in WEIGHTS[h as usize].into_iter().enumerate() {
                                let weight = wx * wy * wz;
                                if weight != 0. {
                                    weights.push((index([i, j, k].map(|n| n as i8 - 1)), weight));
                                }
                            }
                        }
                    }
                    terms.push((powers, weights));
                }
            }
        }
        Self { terms }
    }

    pub fn fit(&self, outlines: &[Outline], ci: usize, pi: usize, budget: f64) -> Correction {
        let mut terms: Vec<_> = self
            .terms
            .iter()
            .map(|(p, weights)| {
                let coeff = weights
                    .iter()
                    .map(|&(i, w)| outlines[i][ci][pi].position.to_vec2() * w)
                    .sum::<Vec2>();
                (*p, coeff)
            })
            .collect();
        // Each seam-corrected monomial has magnitude <= 1 on the half cell.
        // For split-axis powers 0, 1, 2 its factor is respectively t, ±t,
        // or 4t² - 3t, where t runs from 0 at the seam to 1 at the edge.
        // The triangle inequality therefore bounds the *combined* displacement
        // of every discarded term for this point, before integer rounding.
        terms.sort_by(|a, b| a.1.hypot2().total_cmp(&b.1.hypot2()));
        let mut dropped = 0;
        let mut used = 0.;
        for (_, coeff) in &terms {
            used += coeff.hypot();
            if used > budget {
                break;
            }
            dropped += 1;
        }
        terms.drain(..dropped);
        Correction { terms, dropped }
    }
}

pub(super) struct Correction {
    terms: Vec<(Powers, Vec2)>,
    pub dropped: usize,
}

impl Correction {
    pub fn retained(&self) -> usize {
        self.terms.len()
    }

    pub fn eval(&self, local: [f64; 3], axis: usize, signed_distance: f64) -> Vec2 {
        let mut factors = local.map(|x| [1., x, x * x]);
        let t = signed_distance.abs();
        factors[axis] = [t, signed_distance, t * (4. * t - 3.)];
        self.terms
            .iter()
            .map(|(p, c)| {
                *c * (factors[0][p[0] as usize]
                    * factors[1][p[1] as usize]
                    * factors[2][p[2] as usize])
            })
            .sum()
    }
}
