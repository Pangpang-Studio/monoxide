//! Arithmetic and control-flow decisions used by the Spiro solver.
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

/// A symbolic backend may record comparisons as guards on the emitted topology.
/// The integral primitive returns the normalized chord of a polynomial spiral.
pub trait SpiralScalar:
    Copy
    + Default
    + From<f64>
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
    + AddAssign
{
    #[must_use]
    fn mul_add(self, factor: Self, addend: Self) -> Self;
    #[must_use]
    fn hypot(self, other: Self) -> Self;
    #[must_use]
    fn atan2(self, x: Self) -> Self;
    #[must_use]
    fn abs(self) -> Self;
    #[must_use]
    fn floor(self) -> Self;
    #[must_use]
    fn sin(self) -> Self;
    #[must_use]
    fn cos(self) -> Self;
    #[must_use]
    fn midpoint(self, other: Self) -> Self;
    fn lt(self, other: Self) -> bool;
    fn le(self, other: Self) -> bool;
    fn spiral_chord(ks: [Self; 4]) -> (Self, Self);
}

impl SpiralScalar for f64 {
    fn mul_add(self, factor: Self, addend: Self) -> Self {
        self.mul_add(factor, addend)
    }

    fn hypot(self, other: Self) -> Self {
        self.hypot(other)
    }

    fn atan2(self, x: Self) -> Self {
        self.atan2(x)
    }

    fn abs(self) -> Self {
        self.abs()
    }

    fn floor(self) -> Self {
        self.floor()
    }

    fn sin(self) -> Self {
        self.sin()
    }

    fn cos(self) -> Self {
        self.cos()
    }

    fn midpoint(self, other: Self) -> Self {
        self.midpoint(other)
    }

    fn lt(self, other: Self) -> bool {
        self < other
    }

    fn le(self, other: Self) -> bool {
        self <= other
    }

    fn spiral_chord(ks: [Self; 4]) -> (Self, Self) {
        crate::spiro::K(ks).integrate_spiro()
    }
}
