//! Joins between consecutive offset segments at a corner of the source curve.

use kurbo::{BezPath, Point, Vec2};

/// Everything needed to join two offset segments at a corner.
#[derive(Debug, Clone, Copy)]
pub struct Corner {
    /// The corner on the source curve.
    pub pivot: Point,
    /// Unit tangent of the source curve entering the corner.
    pub tan_in: Vec2,
    /// Unit tangent of the source curve leaving the corner.
    pub tan_out: Vec2,
    /// The end of the offset of the incoming segment.
    pub tip_in: Point,
    /// The start of the offset of the outgoing segment.
    pub tip_out: Point,
    /// The signed distance of the offset from the source curve, positive on
    /// the left.
    pub distance: f64,
}

impl Corner {
    /// Appends a join to `path`, whose current point must be `self.tip_in`.
    /// Ends at `self.tip_out`.
    pub fn draw(&self, path: &mut BezPath) {
        let Corner {
            pivot,
            tan_in,
            tan_out,
            tip_in,
            tip_out,
            distance,
        } = *self;

        // Draws a line from `from` to `to` if they are not too close together.
        let mut weld = |from: Point, to: Point| {
            if (to - from).hypot2() > 1e-24 {
                path.line_to(to);
            }
        };

        if !is_corner(tan_in, tan_out) {
            weld(tip_in, tip_out);
            return;
        }

        // On the left side, turning left makes the offset overlap itself.
        if distance * tan_in.cross(tan_out) > 0. {
            // Going through the pivot keeps the winding number of the area
            // covered by the overlap right.
            weld(tip_in, pivot);
            weld(pivot, tip_out);
            return;
        }

        let Some(p) = self.miter_point() else {
            weld(tip_in, tip_out);
            return;
        };

        weld(tip_in, p);
        weld(p, tip_out);
    }

    /// The point where the offsets of the two segments meet, unless it is too
    /// far away.
    fn miter_point(&self) -> Option<Point> {
        let cross = self.tan_in.cross(self.tan_out);
        if cross.abs() < 1e-9 {
            return None;
        }
        let k = (self.tip_out - self.tip_in).cross(self.tan_out) / cross;
        let p = self.tip_in + k * self.tan_in;

        // `k` is negative for outer joins of a very sharp turn, and the miter
        // point has to lie ahead of both tips.
        let ahead_in = k >= 0.;
        let ahead_out = (p - self.tip_out).dot(self.tan_out) <= 0.;

        // Corners sharper than this (in terms of `1 / sin(interior angle / 2)`)
        // are beveled rather than mitered.
        //
        // This is intentionally much looser than the usual 4: glyphs routinely
        // have sharp corners which are meant to be pointy.
        let limit = 10.0;

        (ahead_in && ahead_out && (p - self.pivot).hypot() <= limit * self.distance.abs())
            .then_some(p)
    }
}

/// Whether the turn from `tan_in` to `tan_out` (unit vectors) can be considered
/// as a corner.
///
/// This happens when either of the following is true:
/// - The turn is larger than PI/2: the angle is very sharp!
/// - The spanned parallelogram is large enough.
pub fn is_corner(tan_in: Vec2, tan_out: Vec2) -> bool {
    tan_in.dot(tan_out) < 0. || tan_in.cross(tan_out).abs() > 1e-6
}

#[cfg(test)]
mod tests {
    use kurbo::PathEl;

    use super::*;

    /// A corner where a path going right then turns by `angle` (radians).
    fn corner(angle: f64, distance: f64) -> Corner {
        let tan_in = Vec2::new(1.0, 0.0);
        let tan_out = Vec2::from_angle(angle);
        let pivot = Point::ORIGIN;
        Corner {
            pivot,
            tan_in,
            tan_out,
            tip_in: pivot + distance * tan_in.turn_90(),
            tip_out: pivot + distance * tan_out.turn_90(),
            distance,
        }
    }

    fn run(c: &Corner) -> Vec<Point> {
        let mut path = BezPath::new();
        path.move_to(c.tip_in);
        c.draw(&mut path);
        path.elements()
            .iter()
            .filter_map(|el| match el {
                PathEl::LineTo(p) => Some(*p),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn outer_corner_is_mitered() {
        // Turning left by 90 degrees; the right side is on the outside.
        let pts = run(&corner(std::f64::consts::FRAC_PI_2, -1.0));
        assert_eq!(pts.len(), 2);
        assert!((pts[0] - Point::new(1.0, -1.0)).hypot() < 1e-12, "{pts:?}");
        assert!((pts[1] - Point::new(1.0, 0.0)).hypot() < 1e-12);
    }

    #[test]
    fn inner_corner_goes_through_pivot() {
        let pts = run(&corner(std::f64::consts::FRAC_PI_2, 1.0));
        assert_eq!(pts[0], Point::ORIGIN);
    }

    #[test]
    fn sharp_outer_corner_is_beveled() {
        let c = corner(-std::f64::consts::PI + 0.05, 1.0);
        let pts = run(&c);
        assert_eq!(pts, vec![c.tip_out]);
    }

    #[test]
    fn smooth_junction_adds_no_geometry() {
        let c = corner(1e-9, 1.0);
        assert!(run(&c).len() <= 1);
    }
}
