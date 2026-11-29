//! Second-order Taylor expansion about Regular in normalized design
//! coordinates.
use std::{array, collections::BTreeMap};

use kurbo::{Point, Vec2};

use super::layout::{Outline, TtPoint};

// Sample at both ends of each axis. Smaller steps amplify point-registration
// noise in the second differences when extrapolating to the designspace edges.
const STEP: f64 = 1.0;

pub struct Stencil {
    offsets: Vec<[i8; 3]>,
}

impl Stencil {
    pub fn new(grid: &[[i8; 3]]) -> Self {
        // Centre, six axial neighbours and four signed samples per axis pair.
        Self {
            offsets: grid.iter().copied().filter(|p| p.contains(&0)).collect(),
        }
    }

    pub fn locations(&self) -> Vec<[f64; 3]> {
        self.offsets
            .iter()
            .map(|p| p.map(|x| f64::from(x) * STEP))
            .collect()
    }

    pub fn predict(&self, outlines: &[Outline], grid: &[[i8; 3]]) -> Vec<Outline> {
        let samples: BTreeMap<_, _> = self.offsets.iter().copied().zip(outlines).collect();
        let default = samples[&[0; 3]];
        let mut result = vec![default.clone(); grid.len()];
        for (ci, contour) in default.iter().enumerate() {
            for (pi, point) in contour.iter().enumerate() {
                let polynomial = Taylor2::fit(|offset| samples[&offset][ci][pi].position);
                for (master, coord) in result.iter_mut().zip(grid) {
                    master[ci][pi] = TtPoint::new(
                        polynomial.eval(coord.map(|v| f64::from(v) / STEP)),
                        point.on_curve,
                    );
                }
            }
        }
        result
    }
}

pub(super) struct Taylor2 {
    origin: Point,
    gradient: [Vec2; 3],
    half_diagonal: [Vec2; 3],
    mixed: [Vec2; 3],
}

impl Taylor2 {
    /// The stencil has unit spacing in each local axis. Convert the target
    /// location to this coordinate system before evaluating the polynomial.
    pub(super) fn fit(point: impl Fn([i8; 3]) -> Point) -> Self {
        let origin = point([0; 3]);
        let axial: [_; 3] = array::from_fn(|axis| {
            let mut offset = [0; 3];
            offset[axis] = 1;
            let plus = point(offset) - origin;
            offset[axis] = -1;
            let minus = point(offset) - origin;
            ((plus - minus) * 0.5, (plus + minus) * 0.5)
        });
        let mixed = [(0, 1), (0, 2), (1, 2)].map(|(i, j)| {
            let at = |a, b| {
                let mut offset = [0; 3];
                offset[i] = a;
                offset[j] = b;
                point(offset)
            };
            ((at(1, 1) - at(1, -1)) - (at(-1, 1) - at(-1, -1))) * 0.25
        });
        Self {
            origin,
            gradient: axial.map(|a| a.0),
            half_diagonal: axial.map(|a| a.1),
            mixed,
        }
    }

    pub(super) fn eval(&self, [w, d, x]: [f64; 3]) -> Point {
        let [gw, gd, gx] = self.gradient;
        let [ww, dd, xx] = self.half_diagonal;
        let [wd, wx, dx] = self.mixed;
        self.origin
            + (gw + ww * w + wd * d + wx * x) * w
            + (gd + dd * d + dx * x) * d
            + (gx + xx * x) * x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovers_quadratic_with_axis_interactions() {
        let f = |[w, d, x]: [f64; 3]| {
            Point::new(
                50. + 3. * w - 2. * d + x * x + 7. * w * d,
                -10. + w * w + 6. * d * d - 2. * x + 3. * w * x - 5. * d * x,
            )
        };
        let fit = Taylor2::fit(|offset| f(offset.map(|x| f64::from(x) * STEP)));
        for p in [[0.; 3], [-1., 1., -1.], [0.7, -0.4, 0.13]] {
            assert!(fit.eval(p.map(|v| v / STEP)).distance(f(p)) < 1e-10);
        }
    }
}
