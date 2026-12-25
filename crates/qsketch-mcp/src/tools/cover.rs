//! Coverage with soft edges: what a shape between the pixels covers of each. Whole coordinates are the middles of
//! pixels, as everywhere in these tools, so `[2, 3]` hard and `[2, 3]` soft lie on the same pixel; what is between
//! two whole numbers is between two pixels.

use super::*;

/// How long a piece of a line is looked at in one go, in pixels.
const PIECE: f32 = 32.0;

/// Shapes gathered into one mask: where two cover a pixel, the stronger counts, so that a line that crosses itself
/// is no darker there. Costs what the shapes cover, not what the canvas measures.
pub(super) struct Cover {
    mask: Mask,
}

impl Cover {
    pub fn new(w: u32, h: u32) -> Cover {
        Cover { mask: Mask::new(w, h) }
    }

    fn add(&mut self, x: i32, y: i32, v: u8) {
        if v > self.mask.get(x, y) {
            self.mask.set(x, y, v);
        }
    }

    /// The pixels of the canvas within `reach` of `points`.
    fn near(&self, points: &[Pt], reach: f32) -> IRect {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in points {
            (x0, y0) = (x0.min(p.x), y0.min(p.y));
            (x1, y1) = (x1.max(p.x), y1.max(p.y));
        }
        let (w, h) = (self.mask.width() as f32 - 1.0, self.mask.height() as f32 - 1.0);
        let (x0, y0) = ((x0 - reach).floor().max(0.0), (y0 - reach).floor().max(0.0));
        let (x1, y1) = ((x1 + reach).ceil().min(w), (y1 + reach).ceil().min(h));
        if points.is_empty() || x0 > x1 || y0 > y1 {
            return IRect::EMPTY;
        }
        IRect::new(x0 as i32, y0 as i32, (x1 - x0) as i32 + 1, (y1 - y0) as i32 + 1)
    }

    /// The inside of the polygon through `points`.
    pub fn polygon(&mut self, points: &[Pt]) {
        let b = self.near(points, 1.0);
        if points.len() < 3 || b.is_empty() {
            return;
        }
        // (core counts from a pixel's corner)
        let own: Vec<Pt> = points.iter().map(|p| Pt::new(p.x + 0.5 - b.x as f32, p.y + 0.5 - b.y as f32)).collect();
        let part = Mask::from_polygon(b.w as u32, b.h as u32, &own);
        part.bounds().iter().for_each(|(x, y)| self.add(x + b.x, y + b.y, part.get(x, y)));
    }

    /// The inside of the polygon through `points`, where it laps over itself too (`polygon` leaves that out).
    pub fn polygon_wound(&mut self, points: &[Pt]) {
        let b = self.near(points, 1.0);
        if points.len() < 3 || b.is_empty() {
            return;
        }
        let own: Vec<Pt> = points.iter().map(|p| Pt::new(p.x + 0.5 - b.x as f32, p.y + 0.5 - b.y as f32)).collect();
        let part = Mask::from_polygon_rule(b.w as u32, b.h as u32, &own, true);
        part.bounds().iter().for_each(|(x, y)| self.add(x + b.x, y + b.y, part.get(x, y)));
    }

    /// The line along `path`, `width` across at its start and `end` at its end, with round ends. Thinner than a pixel,
    /// it grows faint.
    pub fn line(&mut self, path: &[Pt], width: f32, end: f32) {
        let long: f32 = path.windows(2).map(|p| p[0].dist(p[1])).sum();
        let mut gone = 0.0;
        // in short pieces, as the box round a long slanted one is mostly pixels it is nowhere near
        let mut pieces: Vec<[Pt; 2]> = Vec::new();
        for p in path.windows(2) {
            let n = (p[0].dist(p[1]) / PIECE).ceil().max(1.0) as usize;
            let on = |k: usize| if k == n { p[1] } else { p[0].lerp(p[1], k as f32 / n as f32) };
            pieces.extend((0..n).map(|k| [on(k), on(k + 1)]));
        }
        if let [only] = path {
            pieces.push([*only; 2]);
        }
        for pair in &pieces {
            let [a, b] = *pair;
            let step = a.dist(b);
            let wide = |t: f32| width + (end - width) * if long > 0.0 { (gone + step * t) / long } else { 0.0 };
            for (x, y) in self.near(pair, width.max(end).max(1.0) / 2.0 + 0.5).iter() {
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let along = (x as f32 - a.x) * dx + (y as f32 - a.y) * dy;
                let t = if step > 0.0 { (along / (step * step)).clamp(0.0, 1.0) } else { 0.0 };
                let off = Pt::new(x as f32, y as f32).dist(Pt::new(a.x + dx * t, a.y + dy * t));
                let w = wide(t);
                let v = (w.max(1.0) / 2.0 + 0.5 - off).clamp(0.0, 1.0) * w.clamp(0.0, 1.0);
                self.add(x, y, (v * 255.0).round() as u8);
            }
            gone += step;
        }
    }

    pub fn finish(mut self) -> Mask {
        self.mask.recompute_bounds();
        self.mask
    }
}

/// A smooth line through `points` (Catmull and Rom's spline), as a path of short steps.
pub(super) fn spline(points: &[Pt]) -> Vec<Pt> {
    let p = |i: i32| points[i.clamp(0, points.len() as i32 - 1) as usize];
    let mut path = Vec::new();
    for i in 0..points.len() as i32 - 1 {
        let (a, b, c, d) = (p(i - 1), p(i), p(i + 1), p(i + 2));
        let steps = (b.dist(c) / 2.0).ceil().clamp(1.0, 50_000.0) as i32;
        let on = |t: f32, a: f32, b: f32, c: f32, d: f32| {
            b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        };
        path.extend((0..steps).map(|k| {
            let t = k as f32 / steps as f32;
            Pt::new(on(t, a.x, b.x, c.x, d.x), on(t, a.y, b.y, c.y, d.y))
        }));
    }
    path.extend(points.last());
    path
}

/// A list of points that may lie between pixels.
pub(super) fn soft_points_arg(a: &Args, key: &str) -> Result<Vec<Pt>> {
    let bad = || anyhow!("{key:?} is a list of points, as [[x, y], ...]");
    let list = a.need(key)?.as_array().ok_or_else(bad)?;
    let one = |v: &Value| match numbers(v)?.as_slice() {
        [x, y] if x.abs() <= FAR && y.abs() <= FAR => Some(Pt::new(*x as f32, *y as f32)),
        _ => None,
    };
    list.iter().map(|p| one(p).ok_or_else(bad)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(points: &[[f32; 2]]) -> Vec<Pt> {
        points.iter().map(|p| Pt::new(p[0], p[1])).collect()
    }

    #[test]
    fn a_soft_line_on_whole_pixels_is_the_hard_one() {
        let mut c = Cover::new(8, 5);
        c.line(&at(&[[1.0, 2.0], [6.0, 2.0]]), 1.0, 1.0);
        let m = c.finish();
        assert_eq!(m.bounds(), IRect::new(1, 2, 6, 1));
        assert!((1..7).all(|x| m.get(x, 2) == 255));
    }

    #[test]
    fn a_line_between_two_rows_is_half_on_each() {
        let mut c = Cover::new(8, 6);
        c.line(&at(&[[1.0, 2.5], [6.0, 2.5]]), 1.0, 1.0);
        let m = c.finish();
        assert!((127..=128).contains(&m.get(3, 2)) && m.get(3, 2) == m.get(3, 3), "{} {}", m.get(3, 2), m.get(3, 3));
        assert_eq!((m.get(3, 1), m.get(3, 4)), (0, 0));
    }

    #[test]
    fn a_line_tapers_and_a_thin_one_is_faint() {
        let mut c = Cover::new(40, 20);
        c.line(&at(&[[4.0, 10.0], [34.0, 10.0]]), 9.0, 1.0);
        let m = c.finish();
        let tall = |x: i32| (0..20).filter(|&y| m.get(x, y) > 127).count();
        assert!(tall(5) >= 8 && tall(33) <= 2 && tall(20) < tall(8), "{} {} {}", tall(5), tall(20), tall(33));
        let mut c = Cover::new(8, 5);
        c.line(&at(&[[1.0, 2.0], [6.0, 2.0]]), 0.5, 0.5);
        assert!((126..=129).contains(&c.finish().get(3, 2)));
    }

    #[test]
    fn a_long_slanted_line_is_whole_along_its_length() {
        let mut c = Cover::new(400, 300);
        c.line(&at(&[[10.0, 10.0], [390.0, 280.0]]), 4.0, 4.0);
        let m = c.finish();
        for k in 0..=1000 {
            let q = Pt::new(10.0, 10.0).lerp(Pt::new(390.0, 280.0), k as f32 / 1000.0);
            assert_eq!(m.get(q.x.round() as i32, q.y.round() as i32), 255, "at {} {}", q.x, q.y);
        }
        assert_eq!((m.get(390, 10), m.get(10, 280)), (0, 0));
    }

    #[test]
    fn a_polygon_covers_whole_pixels_by_their_middles_and_the_canvas_cuts_it() {
        // from the middle of pixel 1 to the middle of pixel 4: half of each of those two
        let mut c = Cover::new(8, 8);
        c.polygon(&at(&[[1.0, 1.0], [4.0, 1.0], [4.0, 4.0], [1.0, 4.0]]));
        let m = c.finish();
        assert_eq!((m.get(2, 2), m.get(5, 2), m.get(0, 2)), (255, 0, 0));
        assert!((126..=129).contains(&m.get(1, 2)) && (126..=129).contains(&m.get(4, 2)));
        let mut c = Cover::new(8, 8);
        c.polygon(&at(&[[-50.0, -50.0], [60.0, -50.0], [60.0, 60.0], [-50.0, 60.0]]));
        assert!(c.finish().is_full());
        let mut c = Cover::new(8, 8);
        c.polygon(&at(&[[20.0, 20.0], [30.0, 20.0], [30.0, 30.0]]));
        assert!(c.finish().is_empty());
    }

    #[test]
    fn a_spline_goes_through_its_points() {
        let points = at(&[[0.0, 0.0], [10.0, 8.0], [20.0, 0.0]]);
        let path = spline(&points);
        assert!(points.iter().all(|p| path.iter().any(|q| q.dist(*p) < 0.001)));
        assert_eq!(spline(&points[..1]).len(), 1);
    }
}
