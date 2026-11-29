use kurbo::{Affine, Point, Rect, Shape};

use super::*;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> CubicBezier {
    CubicBezier::from_kurbo(&Rect::new(x0, y0, x1, y1).to_path(1e-6))
}

fn shape(contours: Vec<CubicBezier>) -> Arc<OutlineExpr> {
    Arc::new(OutlineExpr::Contours(contours))
}

fn winding(contours: &[CubicBezier], point: Point) -> i32 {
    contours.iter().map(|c| c.to_kurbo().winding(point)).sum()
}

#[test]
fn reflected_union_preserves_the_counter_and_the_overlapping_bar() {
    let ring = shape(vec![rect(0., 0., 6., 6.), rect(1., 1., 5., 5.).reversed()]);
    let bar = shape(vec![rect(-1., 2., 7., 3.).reversed()]);
    let transform = Affine::translate((10., 1.)) * Affine::FLIP_X;
    let union = ring.bool(bar, BinaryOp::Union).transformed(transform);
    let parts = evaluate(&union).unwrap();
    assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);

    let mut reference = vec![];
    eval_outline(&union, &mut reference, &mut ()).unwrap();
    for (p, filled) in [
        ((2., 4.), false),
        ((2., 2.5), true),
        ((0.5, 2.5), true),
        ((7.5, 2.5), false),
    ] {
        let q = transform * Point::from(p);
        assert_eq!(winding(&reference, q) != 0, filled);
        assert_eq!(
            parts.iter().map(|c| winding(c, q)).sum::<i32>() != 0,
            filled
        );
    }
}

#[test]
fn mixed_winding_in_one_operand_cannot_cancel_another_operand() {
    let left = rect(0., 0., 1., 1.);
    let right = rect(2., 0., 3., 1.);
    let mixed = shape(vec![left.clone(), right.reversed()]);
    let overlap = shape(vec![left, right]);
    let operands = evaluate(&mixed.bool(overlap, BinaryOp::Union)).unwrap();
    let at = |x| {
        operands
            .iter()
            .map(|c| winding(c, Point::new(x, 0.5)))
            .sum::<i32>()
    };
    assert_eq!(at(0.5), at(2.5));
    assert_eq!(at(0.5).abs(), 2);
    assert_eq!(at(1.5), 0);
}

#[test]
fn cubic_controls_survive_normalization_without_adding_intersections() {
    let mut path = BezPath::new();
    path.move_to((0., 0.));
    path.curve_to((0., 2.), (2., 2.), (2., 0.));
    path.line_to((0., 0.));
    path.close_path();
    let curve = CubicBezier::from_kurbo(&path);
    let opposite = curve.reversed();
    let parts =
        evaluate(&shape(vec![curve.clone()]).bool(shape(vec![opposite.clone()]), BinaryOp::Union))
            .unwrap();
    assert_eq!(parts[0], parts[1]);
    assert!(parts[0] == [curve] || parts[0] == [opposite]);
}

#[test]
fn stroking_a_union_uses_its_merged_perimeter() {
    let union =
        shape(vec![rect(0., 0., 2., 2.)]).bool(shape(vec![rect(1., 0., 3., 2.)]), BinaryOp::Union);
    let stroke = union.stroked(0.1);
    let parts = evaluate(&stroke).unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(winding(&parts[0], Point::new(1., 1.)), 0);
    assert_ne!(winding(&parts[0], Point::new(0.01, 1.)), 0);
}
