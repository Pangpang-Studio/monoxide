//! A font owns the straight-line program for its axis-dependent values. During
//! construction the private glyph builders use copyable handles. Replay needs
//! only the immutable program and its numeric inputs, and may run concurrently.
use std::{
    cell::RefCell,
    ops::{Add, Div, Mul, Neg, Sub},
    sync::Arc,
};

use kurbo::{ParamCurve, ParamCurveArclen, PathSeg, Vec2};
use monoxide_curves::{CubicSegment, cube::CubicSegmentFull, point::Point2D as Point};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Scalar {
    Literal(f64),
    Result(usize),
}
impl Default for Scalar {
    fn default() -> Self {
        Self::Literal(0.)
    }
}
impl From<f64> for Scalar {
    fn from(x: f64) -> Self {
        Self::Literal(x)
    }
}
#[derive(Clone, Copy)]
pub(super) enum Sample {
    Real(f64),
    Point(Point),
    Vector(Vec2),
}
#[derive(Clone, Copy)]
enum Op {
    Sqrt,
    Hypot,
    Atan2,
    Abs,
    Floor,
    Sin,
    Cos,
    Add,
    Sub,
    Mul,
    Div,
    Midpoint,
    Neg,
}
impl Op {
    fn apply(self, a: f64, b: f64) -> f64 {
        match self {
            Self::Sqrt => a.sqrt(),
            Self::Hypot => a.hypot(b),
            Self::Atan2 => a.atan2(b),
            Self::Abs => a.abs(),
            Self::Floor => a.floor(),
            Self::Sin => a.sin(),
            Self::Cos => a.cos(),
            Self::Add => a + b,
            Self::Sub => a - b,
            Self::Mul => a * b,
            Self::Div => a / b,
            Self::Midpoint => a.midpoint(b),
            Self::Neg => -a,
        }
    }
}
#[derive(Clone)]
enum Node {
    Fma(Scalar, Scalar, Scalar),
    SpiralChord([Scalar; 4]),
    ArcLength(Arc<CubicSegmentFull<Position>>, f64),
    Guard {
        a: Scalar,
        b: Scalar,
        inclusive: bool,
        expected: bool,
    },
    Coordinate(Position, bool),
    Input(usize),
    Math(Op, Scalar, Scalar),
    Offset(Position, Vector, bool),
    Scale(Vector, Scalar),
    Between(Position, Position),
    Length(Vector),
}
impl Node {
    fn evaluate(&self, inputs: &[f64; 8], values: &[Sample]) -> Option<Sample> {
        Some(match *self {
            Self::ArcLength(ref segment, t) => {
                let a = segment.start.at(values);
                let seg = match segment.rest {
                    CubicSegment::Line(p) => PathSeg::Line(kurbo::Line::new(a, p.at(values))),
                    CubicSegment::Curve(p, q, r) => PathSeg::Cubic(kurbo::CubicBez::new(
                        a,
                        p.at(values),
                        q.at(values),
                        r.at(values),
                    )),
                };
                let portion = if t == 1. { seg } else { seg.subsegment(0.0..t) };
                Sample::Real(portion.arclen(monoxide_curves::stroke::ARC_LENGTH_ACCURACY))
            }
            Self::Guard {
                a,
                b,
                inclusive,
                expected,
            } => {
                if compare(a.at(values), b.at(values), inclusive) != expected {
                    return None;
                }
                Sample::Real(0.)
            }
            Self::Fma(a, b, c) => Sample::Real(a.at(values).mul_add(b.at(values), c.at(values))),
            Self::SpiralChord(ks) => {
                Sample::Point(sirop::SpiralScalar::spiral_chord(ks.map(|k| k.at(values))).into())
            }
            Node::Coordinate(p, x) => {
                let p = p.at(values);
                Sample::Real(if x { p.x } else { p.y })
            }
            Node::Input(i) => Sample::Real(inputs[i]),
            Node::Math(op, a, b) => Sample::Real(op.apply(a.at(values), b.at(values))),
            Node::Offset(p, d, add) => {
                let p = p.at(values);
                let d = d.at(values);
                Sample::Point(if add { p + d } else { p - d })
            }
            Node::Between(a, b) => Sample::Vector(a.at(values) - b.at(values)),
            Node::Scale(d, k) => Sample::Vector(d.at(values) * k.at(values)),
            Node::Length(d) => {
                let d = d.at(values);
                Sample::Real(d.x.hypot(d.y))
            }
        })
    }
}

fn compare(a: f64, b: f64, inclusive: bool) -> bool {
    if inclusive { a <= b } else { a < b }
}

#[derive(Default)]
struct Recorder {
    nodes: Vec<Node>,
    // Only solver traces need representative values to resolve comparisons.
    master: Option<([f64; 8], Vec<Sample>)>,
}
thread_local! {static RECORDING: RefCell<Option<Recorder>> = const {RefCell::new(None)};}
fn emit(node: Node) -> usize {
    RECORDING.with_borrow_mut(|slot| {
        let rec = slot
            .as_mut()
            .expect("design arithmetic outside a recording");
        if let Some((inputs, values)) = &mut rec.master {
            values.push(
                node.evaluate(inputs, values)
                    .expect("inconsistent master guard"),
            );
        }
        let i = rec.nodes.len();
        rec.nodes.push(node);
        i
    })
}
pub(super) struct Program(Vec<Node>);
impl Program {
    pub fn record<T>(f: impl FnOnce() -> T) -> (Self, T) {
        Self::with_recorder(Recorder::default(), f)
    }

    pub fn extend_at<T>(&self, inputs: [f64; 8], f: impl FnOnce() -> T) -> (Self, T) {
        let rec = Recorder {
            nodes: self.0.clone(),
            master: Some((
                inputs,
                self.evaluate(inputs).expect("unguarded authored design"),
            )),
        };
        Self::with_recorder(rec, f)
    }

    fn with_recorder<T>(rec: Recorder, f: impl FnOnce() -> T) -> (Self, T) {
        struct Scope;
        impl Drop for Scope {
            fn drop(&mut self) {
                RECORDING.with_borrow_mut(Option::take);
            }
        }
        RECORDING.with_borrow_mut(|slot| {
            assert!(slot.is_none());
            *slot = Some(rec);
        });
        let _scope = Scope;
        let result = f();
        let rec = RECORDING.with_borrow_mut(Option::take).unwrap();
        (Self(rec.nodes), result)
    }

    pub fn evaluate(&self, inputs: [f64; 8]) -> Option<Vec<Sample>> {
        let mut values = Vec::with_capacity(self.0.len());
        for node in &self.0 {
            values.push(node.evaluate(&inputs, &values)?);
        }
        Some(values)
    }
}

impl std::ops::AddAssign for Scalar {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Scalar {
    fn compare(self, b: Self, inclusive: bool) -> bool {
        if let (Self::Literal(x), Self::Literal(y)) = (self, b) {
            return compare(x, y, inclusive);
        }
        let expected = RECORDING.with_borrow(|slot| {
            let (_, values) = slot
                .as_ref()
                .unwrap()
                .master
                .as_ref()
                .expect("solver needs a master");
            compare(self.at(values), b.at(values), inclusive)
        });
        emit(Node::Guard {
            a: self,
            b,
            inclusive,
            expected,
        });
        expected
    }
}

impl sirop::SpiralScalar for Scalar {
    fn mul_add(self, b: Self, c: Self) -> Self {
        if let (Self::Literal(a), Self::Literal(b), Self::Literal(c)) = (self, b, c) {
            Self::Literal(a.mul_add(b, c))
        } else {
            Self::Result(emit(Node::Fma(self, b, c)))
        }
    }

    fn spiral_chord(ks: [Self; 4]) -> (Self, Self) {
        if let [
            Self::Literal(a),
            Self::Literal(b),
            Self::Literal(c),
            Self::Literal(d),
        ] = ks
        {
            let (x, y) = sirop::SpiralScalar::spiral_chord([a, b, c, d]);
            return (Self::Literal(x), Self::Literal(y));
        }
        let chord = Position::Result(emit(Node::SpiralChord(ks))).coords();
        (chord.x, chord.y)
    }

    fn hypot(self, other: Self) -> Self {
        self.math(Op::Hypot, other)
    }

    fn atan2(self, other: Self) -> Self {
        self.math(Op::Atan2, other)
    }

    fn abs(self) -> Self {
        self.math(Op::Abs, Self::ZERO)
    }

    fn floor(self) -> Self {
        self.math(Op::Floor, Self::ZERO)
    }

    fn sin(self) -> Self {
        self.math(Op::Sin, Self::ZERO)
    }

    fn cos(self) -> Self {
        self.math(Op::Cos, Self::ZERO)
    }

    fn midpoint(self, other: Self) -> Self {
        self.math(Op::Midpoint, other)
    }

    fn lt(self, other: Self) -> bool {
        self.compare(other, false)
    }

    fn le(self, other: Self) -> bool {
        self.compare(other, true)
    }
}
impl Scalar {
    pub const ZERO: Self = Self::Literal(0.);

    pub(super) fn input(i: usize) -> Self {
        Self::Result(emit(Node::Input(i)))
    }

    pub(super) fn at(self, values: &[Sample]) -> f64 {
        match self {
            Self::Literal(v) => v,
            Self::Result(i) => match values[i] {
                Sample::Real(x) => x,
                _ => unreachable!(),
            },
        }
    }

    fn math(self, op: Op, b: Self) -> Self {
        if let (Self::Literal(x), Self::Literal(y)) = (self, b) {
            Self::Literal(op.apply(x, y))
        } else {
            Self::Result(emit(Node::Math(op, self, b)))
        }
    }

    pub(super) fn arc_length(segment: &Arc<CubicSegmentFull<Position>>, t: f64) -> Self {
        Self::Result(emit(Node::ArcLength(Arc::clone(segment), t)))
    }

    pub(super) fn equal(self, other: Self) -> bool {
        match (self, other) {
            (Self::Literal(a), Self::Literal(b)) => a == b,
            (Self::Result(a), Self::Result(b)) if a == b => true,
            _ => self.compare(other, true) && other.compare(self, true),
        }
    }

    pub(super) fn sqrt(self) -> Self {
        self.math(Op::Sqrt, Self::ZERO)
    }

    pub fn midpoint(self, other: impl Into<Self>) -> Self {
        self.math(Op::Midpoint, other.into())
    }
}
macro_rules! binary {
    ($tr:ident, $fn:ident, $op:ident) => {
        impl $tr for Scalar {
            type Output = Self;

            fn $fn(self, b: Self) -> Self {
                self.math(Op::$op, b)
            }
        }
        impl $tr<f64> for Scalar {
            type Output = Self;

            fn $fn(self, b: f64) -> Self {
                self.math(Op::$op, b.into())
            }
        }
        impl $tr<Scalar> for f64 {
            type Output = Scalar;

            fn $fn(self, b: Scalar) -> Scalar {
                Scalar::from(self).math(Op::$op, b)
            }
        }
    };
}
binary!(Add, add, Add);
binary!(Sub, sub, Sub);
binary!(Mul, mul, Mul);
binary!(Div, div, Div);
impl Neg for Scalar {
    type Output = Self;

    fn neg(self) -> Self {
        self.math(Op::Neg, 0.0.into())
    }
}

/// Coordinates used by shape helpers that place their x and y independently.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Point2D {
    pub x: Scalar,
    pub y: Scalar,
}
impl Point2D {
    pub fn new(x: impl Into<Scalar>, y: impl Into<Scalar>) -> Self {
        Self {
            x: x.into(),
            y: y.into(),
        }
    }

    pub fn to_vec2(self) -> Vector {
        Vector::new(self.x, self.y)
    }
}
impl<X: Into<Scalar>, Y: Into<Scalar>> From<(X, Y)> for Point2D {
    fn from((x, y): (X, Y)) -> Self {
        Self::new(x, y)
    }
}
impl<X: Into<Scalar>, Y: Into<Scalar>> Sub<(X, Y)> for Point2D {
    type Output = Self;

    fn sub(self, (x, y): (X, Y)) -> Self {
        Self {
            x: self.x - x.into(),
            y: self.y - y.into(),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Position {
    Coordinates(Point2D),
    Result(usize),
}
impl<T: Into<Point2D>> From<T> for Position {
    fn from(t: T) -> Self {
        Self::Coordinates(t.into())
    }
}
impl Position {
    pub fn coords(self) -> Point2D {
        match self {
            Self::Coordinates(p) => p,
            Self::Result(_) => Point2D::new(
                Scalar::Result(emit(Node::Coordinate(self, true))),
                Scalar::Result(emit(Node::Coordinate(self, false))),
            ),
        }
    }

    pub(super) fn at(self, v: &[Sample]) -> Point {
        match self {
            Self::Coordinates(p) => Point::new(p.x.at(v), p.y.at(v)),
            Self::Result(i) => match v[i] {
                Sample::Point(p) => p,
                _ => unreachable!(),
            },
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Vector {
    Coordinates(Scalar, Scalar),
    Result(usize),
}
impl Vector {
    pub fn new(x: Scalar, y: Scalar) -> Self {
        Self::Coordinates(x, y)
    }

    pub(super) fn at(self, v: &[Sample]) -> Vec2 {
        match self {
            Self::Coordinates(x, y) => Vec2::new(x.at(v), y.at(v)),
            Self::Result(i) => match v[i] {
                Sample::Vector(d) => d,
                _ => unreachable!(),
            },
        }
    }

    pub fn length(self) -> Scalar {
        Scalar::Result(emit(Node::Length(self)))
    }
}
impl<X: Into<Scalar>, Y: Into<Scalar>> From<(X, Y)> for Vector {
    fn from((x, y): (X, Y)) -> Self {
        Self::new(x.into(), y.into())
    }
}
impl Mul<Scalar> for Vector {
    type Output = Self;

    fn mul(self, k: Scalar) -> Self {
        Self::Result(emit(Node::Scale(self, k)))
    }
}
impl Sub for Position {
    type Output = Vector;

    fn sub(self, b: Self) -> Vector {
        Vector::Result(emit(Node::Between(self, b)))
    }
}
impl Add<Vector> for Position {
    type Output = Self;

    fn add(self, d: Vector) -> Self {
        Self::Result(emit(Node::Offset(self, d, true)))
    }
}
impl Sub<Vector> for Position {
    type Output = Self;

    fn sub(self, d: Vector) -> Self {
        Self::Result(emit(Node::Offset(self, d, false)))
    }
}

impl Mul<f64> for Vector {
    type Output = Self;

    fn mul(self, k: f64) -> Self {
        self * Scalar::from(k)
    }
}
impl<X: Into<Scalar>, Y: Into<Scalar>> Add<(X, Y)> for Point2D {
    type Output = Self;

    fn add(self, (x, y): (X, Y)) -> Self {
        Self {
            x: self.x + x.into(),
            y: self.y + y.into(),
        }
    }
}

impl std::iter::Sum for Scalar {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::from(-0.), |sum, x| sum + x)
    }
}
