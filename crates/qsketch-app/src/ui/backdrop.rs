//! The pattern in the canvas area while nothing is open there: twelve-fold
//! star strapwork in the theme's colors, fading out toward the edges.
//!
//! It is Hankin's "polygons in contact": over a tiling of dodecagons, hexagons
//! and squares, two strands leave the middle of every tile edge at the same
//! angle and run until they meet the ones from its other edges. The angle is
//! the same in every tile, so the strands cross from one into the next in
//! straight lines.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use egui::epaint::{Mesh, PathStroke, Shape, TessellationOptions, Tessellator};
use egui::{Color32, Pos2, Rect, Ui, Vec2};

use crate::ui::theme::Palette;

/// How far a strand leans from square on to the tile edge it starts at. At 15°
/// a dodecagon's strands run straight across it to the fifth edge on.
const LEAN: f32 = PI / 12.0;

fn dir(angle: f32) -> Vec2 {
    Vec2::new(angle.cos(), angle.sin())
}

/// The lines of the pattern.
#[derive(Default)]
struct Pattern {
    /// The strands, each from one tile edge's middle to another's.
    strands: Vec<Vec<Pos2>>,
    /// The small rosette in the middle of each dodecagon.
    rosettes: Vec<Vec<Pos2>>,
    /// The centers of the hexagons and squares.
    studs: Vec<Pos2>,
}

impl Pattern {
    /// The strands of a hexagon or a square with an edge square on to `turn`:
    /// from each edge's middle in to where it meets its neighbor's, and out.
    fn star(&mut self, center: Pos2, sides: usize, apothem: f32, turn: f32) {
        let half = PI / sides as f32;
        let inner = apothem * LEAN.sin() / (LEAN + half).sin();
        for k in 0..sides {
            let a = turn + k as f32 * 2.0 * half;
            self.strands.push(vec![
                center + dir(a) * apothem,
                center + dir(a + half) * inner,
                center + dir(a + 2.0 * half) * apothem,
            ]);
        }
        self.studs.push(center);
    }

    /// A {12/5} star: twelve chords, each cut into pieces so its color can
    /// follow the fade.
    fn chords(center: Pos2, radius: f32, turn: f32, pieces: usize) -> impl Iterator<Item = Vec<Pos2>> {
        (0..12).map(move |k| {
            let a = turn + k as f32 * TAU / 12.0;
            let (from, to) = (center + dir(a) * radius, center + dir(a + 5.0 * TAU / 12.0) * radius);
            (0..=pieces).map(|i| from.lerp(to, i as f32 / pieces as f32)).collect()
        })
    }

    /// Cover `rect`, with a dodecagon in the middle of it and `pitch` between
    /// one dodecagon and the next.
    fn new(rect: Rect, pitch: f32) -> Self {
        let mut out = Self::default();
        let root3 = 3f32.sqrt();
        let side = pitch / (3.0 + root3);
        let (across, down) = (Vec2::new(pitch, 0.0), Vec2::new(pitch / 2.0, pitch * root3 / 2.0));
        let near = rect.expand(pitch);
        let rows = (near.height() / 2.0 / down.y).ceil() as i32;
        let cols = (near.width() / 2.0 / pitch).ceil() as i32 + rows / 2 + 1;
        for j in -rows..=rows {
            for i in -cols..=cols {
                let at = rect.center() + across * i as f32 + down * j as f32;
                if !near.contains(at) {
                    continue;
                }
                let apothem = side * (2.0 + root3) / 2.0;
                out.strands.extend(Self::chords(at, apothem, 0.0, 8));
                out.rosettes.extend(Self::chords(at, apothem * 0.235, PI / 12.0, 1));
                // The squares and hexagons this dodecagon is the first of.
                for k in 0..3 {
                    let a = k as f32 * PI / 3.0;
                    out.star(at + dir(a) * pitch / 2.0, 4, side / 2.0, a);
                }
                for a in [PI / 6.0, PI / 2.0] {
                    out.star(at + dir(a) * pitch / root3, 6, side * root3 / 2.0, PI / 6.0);
                }
            }
        }
        out
    }
}

#[derive(Clone, PartialEq)]
struct Key {
    rect: Rect,
    pixels_per_point: f32,
    ground: Color32,
    ink: Color32,
}

/// Paint the pattern over `rect`. The mesh is kept until the area, the scale
/// or the theme changes, so an idle window does not build it again.
pub fn paint(ui: &Ui, rect: Rect, p: &Palette) {
    let key = Key { rect, pixels_per_point: ui.ctx().pixels_per_point(), ground: p.bg, ink: p.accent };
    let id = egui::Id::new("canvas_backdrop");
    let mesh = match ui.data(|d| d.get_temp::<(Key, Arc<Mesh>)>(id)) {
        Some((k, mesh)) if k == key => mesh,
        _ => {
            let mesh = Arc::new(build(&key));
            ui.data_mut(|d| d.insert_temp(id, (key, mesh.clone())));
            mesh
        }
    };
    ui.painter().rect_filled(rect, 0.0, p.bg);
    ui.painter().add(Shape::Mesh(mesh));
}

fn build(key: &Key) -> Mesh {
    let mut mesh = Mesh::default();
    let rect = key.rect;
    if !rect.is_positive() {
        return mesh;
    }
    let pitch = (rect.width().min(rect.height()) * 0.42).clamp(190.0, 340.0);
    let pattern = Pattern::new(rect, pitch);
    let (ground, ink, center) = (key.ground, key.ink, rect.center());
    let reach = rect.size().length() / 2.0;
    // Colors are mixed into the ground rather than see-through, so strands
    // that cross do not add up to brighter spots.
    let shade = move |at: Pos2, strength: f32| {
        let t = (at.distance(center) / reach).clamp(0.0, 1.0);
        let fade = 1.0 - 0.86 * t * t * (3.0 - 2.0 * t);
        ground.lerp_to_gamma(ink, strength * fade)
    };
    let mut tess = Tessellator::new(key.pixels_per_point, TessellationOptions::default(), [1, 1], Vec::new());
    let mut line = |points: &[Pos2], width: f32, strength: f32| {
        // A little past each end, so a strand joins the next tile's without a seam.
        let mut points = points.to_vec();
        let n = points.len();
        let (first, last) = ((points[0] - points[1]).normalized(), (points[n - 1] - points[n - 2]).normalized());
        points[0] += first;
        points[n - 1] += last;
        let stroke = PathStroke::new_uv(width, move |_, at| shade(at, strength));
        tess.tessellate_shape(Shape::line(points, stroke), &mut mesh);
    };
    // Straps: a wide line, then a narrower one inside all of them, which
    // leaves two fine edges that join up wherever straps cross.
    let strap = pitch * 0.017;
    for s in &pattern.strands {
        line(s, strap, 0.5);
    }
    for s in &pattern.strands {
        line(s, strap - 2.0, 0.09);
    }
    for r in &pattern.rosettes {
        line(r, 1.0, 0.42);
    }
    for &at in &pattern.studs {
        tess.tessellate_shape(Shape::circle_filled(at, pitch * 0.0075, shade(at, 0.6)), &mut mesh);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every strand carries on into the next tile: at each edge's middle two
    /// ends come in from either side, each with one straight across from it.
    #[test]
    fn strands_cross_from_tile_to_tile_in_straight_lines() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
        let p = Pattern::new(rect, 240.0);
        let ends: Vec<(Pos2, Vec2)> = p
            .strands
            .iter()
            .flat_map(|s| {
                let n = s.len();
                [(s[0], (s[1] - s[0]).normalized()), (s[n - 1], (s[n - 2] - s[n - 1]).normalized())]
            })
            .collect();
        let inside: Vec<_> = ends.iter().filter(|(at, _)| rect.contains(*at)).collect();
        assert!(inside.len() > 200);
        for (at, way) in inside {
            let here: Vec<Vec2> = ends.iter().filter(|(b, _)| b.distance(*at) < 0.05).map(|(_, w)| *w).collect();
            assert_eq!(here.len(), 4, "ends at {at:?}");
            assert!(here.iter().any(|w| (*w + *way).length() < 0.01), "a kink at {at:?}");
        }
    }

    #[test]
    fn a_window_of_any_size_gets_a_pattern() {
        for size in [Vec2::ZERO, Vec2::new(40.0, 900.0), Vec2::new(3840.0, 2160.0)] {
            let key = Key {
                rect: Rect::from_min_size(Pos2::ZERO, size),
                pixels_per_point: 1.0,
                ground: Color32::BLACK,
                ink: Color32::WHITE,
            };
            let mesh = build(&key);
            assert!(mesh.is_valid());
            assert_eq!(mesh.is_empty(), size == Vec2::ZERO);
        }
    }
}
