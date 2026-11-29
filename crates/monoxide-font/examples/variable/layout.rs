//! Match contours and their corners, then fit one quadratic subdivision across
//! masters.
use anyhow::{Result, bail, ensure};
use kurbo::{Affine, ParamCurve, PathEl, Point, QuadBez, Shape, Vec2, flatten};
use monoxide_curves::CubicBezier;
use serde::Serialize;

use super::UPEM;

// All tolerances below are measured on the output font grid.
const FIT_ERROR: f64 = 0.35;

// Finite differences operate on sub-grid coordinates. Round only on export.
#[derive(Clone, Copy, Serialize)]
#[serde(into = "(i32, i32, bool)")]
pub struct TtPoint {
    pub position: Point,
    pub on_curve: bool,
}

impl From<TtPoint> for (i32, i32, bool) {
    fn from(p: TtPoint) -> Self {
        (
            p.position.x.round() as i32,
            p.position.y.round() as i32,
            p.on_curve,
        )
    }
}

impl TtPoint {
    pub fn new(position: Point, on_curve: bool) -> Self {
        Self { position, on_curve }
    }
}

pub type Outline = Vec<Vec<TtPoint>>;

struct Contour {
    points: Vec<Point>,
    anchors: Vec<usize>,
    center: Point,
    area: f64,
}

impl Contour {
    fn new(curve: &CubicBezier, corners: bool) -> Result<Option<Self>> {
        ensure!(curve.closed, "open contour");
        let path = Affine::scale(f64::from(UPEM)) * curve.to_kurbo();
        // A contour confined to one grid row or column has zero filled area
        // after quantization (e.g. the sliver at the bottom of heavy 3).
        let bounds = path.control_box();
        if bounds.x0.round() == bounds.x1.round() || bounds.y0.round() == bounds.y1.round() {
            return Ok(None);
        }
        let area = path.area();
        let mut points = Vec::new();
        flatten(path, 0.04, |el| {
            if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el
                && points
                    .last()
                    .is_none_or(|prev: &Point| prev.distance(p) > 0.01)
            {
                points.push(p);
            }
        });
        if points.len() > 1 && points[0].distance(*points.last().unwrap()) < 0.01 {
            points.pop();
        }
        let n = points.len();
        ensure!(n >= 3 && area.abs() > 0.01, "degenerate contour");
        let bbox = kurbo::Rect::from_points(points[0], points[0]);
        let center = points.iter().fold(bbox, |r, p| r.union_pt(*p)).center();
        // Keep corners explicit, so each moves as a vertex through the designspace.
        let mut anchors: Vec<_> = (0..n)
            .filter(|&i| {
                let incoming = points[i] - points[(i + n - 1) % n];
                let outgoing = points[(i + 1) % n] - points[i];
                incoming.normalize().dot(outgoing.normalize()) < 0.97
            })
            .collect();
        if anchors.is_empty() || !corners {
            anchors.clear();
            // Smooth closed curves have no intrinsic first point. Four directional
            // extrema give bowls and dots a seam and corresponding curved spans.
            for (x, y) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)] {
                let d = Vec2::new(x, y);
                anchors.push(
                    (0..n)
                        .max_by(|&a, &b| {
                            points[a]
                                .to_vec2()
                                .dot(d)
                                .total_cmp(&points[b].to_vec2().dot(d))
                        })
                        .unwrap(),
                );
            }
            anchors.sort_unstable();
            anchors.dedup();
        }
        Ok(Some(Self {
            points,
            anchors,
            center,
            area,
        }))
    }

    fn spans(&self, rotation: usize) -> Vec<Span> {
        let count = self.anchors.len();
        (0..count)
            .map(|i| {
                let start = self.anchors[(rotation + i) % count];
                let end = self.anchors[(rotation + i + 1) % count];
                let mut pts = vec![self.points[start]];
                let mut j = start;
                loop {
                    j = (j + 1) % self.points.len();
                    pts.push(self.points[j]);
                    if j == end {
                        break;
                    }
                }
                Span::new(pts)
            })
            .collect()
    }

    fn alignment(&self, reference: &Self) -> Option<(f64, usize)> {
        let n = self.anchors.len();
        if n != reference.anchors.len() || self.area.signum() != reference.area.signum() {
            return None;
        }
        (0..n)
            .map(|shift| {
                let error: f64 = (0..n)
                    .map(|i| {
                        let a = self.points[self.anchors[(i + shift) % n]] - self.center;
                        let b = reference.points[reference.anchors[i]] - reference.center;
                        (a - b).hypot2()
                    })
                    .sum();
                let score = error / n as f64 + self.center.distance_squared(reference.center);
                (score, shift)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

struct Span {
    points: Vec<Point>,
    distances: Vec<f64>,
}

impl Span {
    fn new(points: Vec<Point>) -> Self {
        let mut distances = vec![0.];
        for pair in points.windows(2) {
            distances.push(distances.last().unwrap() + pair[0].distance(pair[1]));
        }
        let total = *distances.last().unwrap();
        for d in &mut distances {
            *d /= total;
        }
        Self { points, distances }
    }

    fn at(&self, t: f64) -> Point {
        let i = self
            .distances
            .partition_point(|&d| d < t)
            .clamp(1, self.points.len() - 1);
        let start = self.distances[i - 1];
        self.points[i - 1].lerp(self.points[i], (t - start) / (self.distances[i] - start))
    }

    fn fits(&self, q: QuadBez, start: f64, end: f64) -> bool {
        let fits = |t| q.eval((t - start) / (end - start)).distance(self.at(t)) <= FIT_ERROR;
        let from = self.distances.partition_point(|&d| d <= start);
        let to = self.distances.partition_point(|&d| d < end);
        self.distances[from..to].iter().all(|&t| fits(t))
            && [0.25, 0.75].iter().all(|u| fits(start + (end - start) * u))
    }
}

fn fit(
    spans: &[&Span],
    start: f64,
    end: f64,
    depth: usize,
    out: &mut [Vec<TtPoint>],
) -> Result<()> {
    let mid = (start + end) / 2.;
    let mut quads = Vec::with_capacity(spans.len());
    for span in spans {
        let a = span.at(start);
        let b = span.at(end);
        let m = span.at(mid);
        let control = m + (m - a.midpoint(b));
        let q = QuadBez::new(a, control, b);
        if !span.fits(q, start, end) {
            ensure!(depth < 16, "shared fit exceeded subdivision limit");
            fit(spans, start, mid, depth + 1, out)?;
            return fit(spans, mid, end, depth + 1, out);
        }
        quads.push(q);
    }
    let straight = quads
        .iter()
        .all(|q| q.p1.distance(q.p0.midpoint(q.p2)) < 0.01);
    for (points, q) in out.iter_mut().zip(quads) {
        points.push(TtPoint::new(q.p0, true));
        if !straight {
            points.push(TtPoint::new(q.p1, false));
        }
    }
    Ok(())
}

pub fn glyph(shapes: &[&[CubicBezier]]) -> Result<Vec<Outline>> {
    // A shallower bend can cross the corner threshold as the weight changes.
    // In that case use support points for the whole set of masters.
    match fit_contours(shapes, true) {
        Ok(outlines) => Ok(outlines),
        Err(_) => fit_contours(shapes, false),
    }
}

fn fit_contours(shapes: &[&[CubicBezier]], corners: bool) -> Result<Vec<Outline>> {
    let mut masters = shapes
        .iter()
        .map(|curves| {
            curves
                .iter()
                .filter_map(|c| Contour::new(c, corners).transpose())
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        masters.iter().all(|m| m.len() == masters[0].len()),
        "filled contour count changes"
    );
    let mut outlines = (0..masters.len())
        .map(|_| Outline::new())
        .collect::<Vec<_>>();
    let (default, others) = masters.split_first_mut().unwrap();
    for reference in default {
        let mut matched = vec![reference.spans(0)];
        for contours in &mut *others {
            let best = contours
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    let (score, shift) = c.alignment(reference)?;
                    Some((score, shift, i))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, shift, index)) = best else {
                bail!("corner count or winding changes")
            };
            matched.push(contours.remove(index).spans(shift));
        }
        let mut fitted: Vec<_> = matched.iter().map(|_| Vec::new()).collect();
        for i in 0..reference.anchors.len() {
            let spans = matched.iter().map(|m| &m[i]).collect::<Vec<_>>();
            fit(&spans, 0., 1., 0, &mut fitted)?;
        }
        for (outline, points) in outlines.iter_mut().zip(fitted) {
            outline.push(points);
        }
    }
    Ok(outlines)
}
