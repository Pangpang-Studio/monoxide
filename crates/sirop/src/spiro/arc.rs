use super::K as SpiroK;
use crate::{
    Point, SpiralScalar,
    bez::{self, Ctx, Strand},
};

/// An [`Arc`] is defined as:
///
/// $$
/// \int_{-\frac{1}{2}}^{\frac{1}{2}} \exp\left(i \left(k\_0 s + \frac{ k\_1
/// s^2}{2} + \frac{k\_2 s^3}{6} + \frac{k\_3 s^4}{24}\right)\right) ds
/// $$
#[cfg_attr(doc, katexit::katexit)]
#[derive(Debug, Clone, Copy)]
pub struct Arc<S = f64> {
    pub p0: Point<S>,
    pub p1: Point<S>,

    rot: S,
    ks: SpiroK<S>,

    pub derive_x0: S,
    pub derive_y0: S,
    pub derive_x1: S,
    pub derive_y1: S,

    pub len: S,
    pub bend: S,
}

impl<S: SpiralScalar> Arc<S> {
    #[allow(clippy::similar_names)]
    #[must_use]
    pub fn new(ks: SpiroK<S>, p0: Point<S>, p1: Point<S>) -> Self {
        let (x0, y0) = p0;
        let (x1, y1) = p1;
        let seg_ch = (x1 - x0).hypot(y1 - y0);
        let seg_th = (y1 - y0).atan2(x1 - x0);

        let (sx, sy) = S::spiral_chord(ks.0);
        let ch = sx.hypot(sy);
        let th = sy.atan2(sx);
        let arc_len = seg_ch / ch;

        let rot = seg_th - th;
        let theta_left = rot + ks.theta(-S::from(0.5), -S::from(0.5));
        let theta_right = rot + ks.theta(S::from(0.5), S::from(0.5));

        Self {
            p0,
            p1,
            ks,
            rot,
            derive_x0: arc_len * theta_left.cos(),
            derive_y0: arc_len * theta_left.sin(),
            derive_x1: arc_len * theta_right.cos(),
            derive_y1: arc_len * theta_right.sin(),
            len: seg_ch / ch,
            bend: ks.bend(),
        }
    }

    #[must_use]
    pub fn to_cubic(&self) -> bez::Strand<S> {
        bez::Strand::Cubic {
            start: self.p0,
            c1: (
                self.p0.0 + self.derive_x0 / S::from(3.),
                self.p0.1 + self.derive_y0 / S::from(3.),
            ),
            c2: (
                self.p1.0 - self.derive_x1 / S::from(3.),
                self.p1.1 - self.derive_y1 / S::from(3.),
            ),
            end: self.p1,
        }
    }

    #[must_use]
    pub fn eval(&self, at: S) -> Point<S> {
        let t = at - S::from(0.5);
        self.eval_k_sub(t, &self.ks.divide(-S::from(0.5), t))
    }

    fn eval_k_sub(&self, t: S, k_sub: &SpiroK<S>) -> Point<S> {
        let th_sub = self.rot + self.ks.theta(-S::from(0.5), t);
        let cth = (t + S::from(0.5)) * self.len * th_sub.cos();
        let sth = (t + S::from(0.5)) * self.len * th_sub.sin();
        let (sx, sy) = S::spiral_chord(k_sub.0);
        let x_mid = cth.mul_add(sx, sth.mul_add(-sy, self.p0.0));
        let y_mid = cth.mul_add(sy, sth.mul_add(sx, self.p0.1));
        (x_mid, y_mid)
    }

    #[must_use]
    pub fn derivative(&self, at: S) -> Point<S> {
        let t = at - S::from(0.5);
        let theta = self.rot + self.ks.theta(t, t);
        (self.len * theta.cos(), self.len * theta.sin())
    }

    #[must_use]
    pub fn subdivide(&self, at: S) -> (Self, Self) {
        let t = at - S::from(0.5);
        let k_sub = self.ks.divide(-S::from(0.5), t);
        let k_sub_rear = self.ks.divide(t, S::from(0.5));

        let mid = self.eval_k_sub(t, &k_sub);
        (
            Self::new(k_sub, self.p0, mid),
            Self::new(k_sub_rear, mid, self.p1),
        )
    }

    #[must_use]
    pub(crate) fn subdivisions(&self, delta: S) -> Vec<Self> {
        fn go<S: SpiralScalar>(this: Arc<S>, delta: S, depth: usize, sink: &mut Vec<Arc<S>>) {
            if depth > 5 || this.bend.le(delta) {
                sink.push(this);
                return;
            }
            let (head, tail) = this.subdivide(S::from(0.5));
            go(head, delta, depth + 1, sink);
            go(tail, delta, depth + 1, sink);
        }

        let mut sink = Vec::with_capacity(32);
        go(*self, delta, 0, &mut sink);
        sink
    }

    pub(crate) fn render_bez<C: Ctx<S>>(&self, ctx: &mut C, delta: S) {
        const ARC_STRAIGHT_EPSILON: f64 = 1e-8;
        if self.bend.le(S::from(ARC_STRAIGHT_EPSILON)) {
            ctx.line_to(self.p1);
            return;
        }
        for part in self.subdivisions(delta) {
            let Strand::Cubic { c1, c2, end, .. } = part.to_cubic() else {
                unreachable!();
            };
            ctx.cubic_to(c1, c2, end);
        }
    }
}
