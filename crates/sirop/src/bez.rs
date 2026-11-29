mod strand;

pub use self::strand::{Ctx as StrandCtx, Strand};
use crate::Point;

pub trait Ctx<S = f64> {
    fn move_to(&mut self, to: Point<S>);
    fn line_to(&mut self, to: Point<S>);
    fn cubic_to(&mut self, c1: Point<S>, c2: Point<S>, to: Point<S>);

    fn mark_knot(&mut self, _idx: usize) {}

    fn start(&mut self) {}
    fn end(&mut self) {}
}
