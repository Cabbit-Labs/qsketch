//! Whole-document and layer operations: canvas/image resize, flips, rotation,
//! crop, fills, gradients, floating (move) pixels and color adjustments.
//! Every function mutates a `DocState` and returns the dirty pixel rect where
//! that is meaningful (empty rect = nothing changed; callers mark everything
//! dirty for structural changes).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::blend::src_over;
use crate::color::{Hsv, Rgba8};
use crate::composite::Composite;
use crate::document::DocState;
use crate::geom::{IRect, Pt};
use crate::layer::Layer;
use crate::mask::Mask;
use crate::raster::{Raster, ResizeFilter};

/// Anchor for canvas resize (Photoshop's 3×3 grid).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[default]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    pub const ALL: [Anchor; 9] = [
        Anchor::TopLeft,
        Anchor::Top,
        Anchor::TopRight,
        Anchor::Left,
        Anchor::Center,
        Anchor::Right,
        Anchor::BottomLeft,
        Anchor::Bottom,
        Anchor::BottomRight,
    ];

    /// Offset of the old content inside the new canvas.
    pub fn offset(self, old_w: u32, old_h: u32, new_w: u32, new_h: u32) -> (i32, i32) {
        let dw = new_w as i32 - old_w as i32;
        let dh = new_h as i32 - old_h as i32;
        let x = match self {
            Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => 0,
            Anchor::Top | Anchor::Center | Anchor::Bottom => dw / 2,
            _ => dw,
        };
        let y = match self {
            Anchor::TopLeft | Anchor::Top | Anchor::TopRight => 0,
            Anchor::Left | Anchor::Center | Anchor::Right => dh / 2,
            _ => dh,
        };
        (x, y)
    }
}

/// Apply a whole-canvas transform to a layer's picture in every frame:
/// `raster` (the current frame) and each owned cel of the other frames.
/// The document's cels must be in sync (`DocState::sync_cels`) first.
fn transform_frames(l: &mut Layer, frames: usize, current: usize, f: impl Fn(&Raster) -> Raster) {
    l.raster = f(&l.raster);
    if !l.animated() || l.cels.len() != frames {
        return;
    }
    let owner = l.cel_owner(current);
    for (i, c) in l.cels.iter_mut().enumerate() {
        if i == owner {
            c.image = l.raster.clone();
        } else if c.link.is_none() {
            c.image = f(&c.image);
        } else {
            c.image = Raster::new(l.raster.width(), l.raster.height());
        }
    }
}

pub fn resize_canvas(doc: &mut DocState, new_w: u32, new_h: u32, anchor: Anchor) {
    let (ox, oy) = anchor.offset(doc.width, doc.height, new_w.max(1), new_h.max(1));
    resize_canvas_at(doc, new_w, new_h, ox, oy);
}

/// [`resize_canvas`] with the old canvas's top-left landing at `(ox, oy)`.
pub fn resize_canvas_at(doc: &mut DocState, new_w: u32, new_h: u32, ox: i32, oy: i32) {
    // The cell grid can't follow a canvas change: tilemaps become pixels.
    crate::tilemap::detach_all(doc);
    crate::vector::detach_all(doc);
    crate::text::detach_all(doc);
    let new_w = new_w.max(1);
    let new_h = new_h.max(1);
    doc.sync_cels();
    let (nf, cur) = (doc.frames.len(), doc.frame);
    for l in &mut doc.layers {
        transform_frames(l, nf, cur, |r| r.with_canvas_size(new_w, new_h, ox, oy));
        if let Some(m) = &l.mask {
            l.mask = Some(Arc::new(m.with_canvas_size_keep(new_w, new_h, ox, oy)));
        }
    }
    doc.selection = doc.selection.as_ref().map(|m| Arc::new(m.with_canvas_size(new_w, new_h, ox, oy)));
    doc.width = new_w;
    doc.height = new_h;
    crate::slice::offset_all(doc, ox, oy);
    let (dx, dy) = (ox as f32, oy as f32);
    crate::smart::map_all(doc, |p| Pt::new(p.x + dx, p.y + dy), Some((1.0, 1.0)));
}

pub fn resize_image(doc: &mut DocState, new_w: u32, new_h: u32, filter: ResizeFilter) {
    // The cell grid can't follow a canvas change: tilemaps become pixels.
    crate::tilemap::detach_all(doc);
    crate::vector::detach_all(doc);
    crate::text::detach_all(doc);
    let new_w = new_w.max(1);
    let new_h = new_h.max(1);
    doc.sync_cels();
    let (nf, cur) = (doc.frames.len(), doc.frame);
    for l in &mut doc.layers {
        transform_frames(l, nf, cur, |r| r.resized(new_w, new_h, filter));
        if let Some(m) = &l.mask {
            l.mask = Some(Arc::new(m.resized(new_w, new_h)));
        }
    }
    let (sx, sy) = (new_w as f32 / doc.width as f32, new_h as f32 / doc.height as f32);
    doc.selection = None;
    doc.width = new_w;
    doc.height = new_h;
    crate::slice::scale_all(doc, sx, sy);
    // Smart objects scale their placement and redraw from the originals.
    crate::smart::map_all(doc, |p| Pt::new(p.x * sx, p.y * sy), Some((sx, sy)));
}

pub fn crop(doc: &mut DocState, rect: IRect) {
    // The cell grid can't follow a canvas change: tilemaps become pixels.
    crate::tilemap::detach_all(doc);
    crate::vector::detach_all(doc);
    crate::text::detach_all(doc);
    let r = rect.intersect(&doc.rect());
    if r.is_empty() {
        return;
    }
    doc.sync_cels();
    let (nf, cur) = (doc.frames.len(), doc.frame);
    for l in &mut doc.layers {
        transform_frames(l, nf, cur, |x| x.crop(r));
        if let Some(m) = &l.mask {
            l.mask = Some(Arc::new(m.with_canvas_size(r.w as u32, r.h as u32, -r.x, -r.y)));
        }
    }
    doc.selection = None;
    doc.width = r.w as u32;
    doc.height = r.h as u32;
    crate::slice::offset_all(doc, -r.x, -r.y);
    let (dx, dy) = (-r.x as f32, -r.y as f32);
    crate::smart::map_all(doc, |p| Pt::new(p.x + dx, p.y + dy), Some((1.0, 1.0)));
}

pub fn flip_horizontal(doc: &mut DocState) {
    // The cell grid can't follow a canvas change: tilemaps become pixels.
    crate::tilemap::detach_all(doc);
    crate::vector::detach_all(doc);
    crate::text::detach_all(doc);
    doc.sync_cels();
    let (nf, cur) = (doc.frames.len(), doc.frame);
    for l in &mut doc.layers {
        transform_frames(l, nf, cur, |r| r.flipped_h());
        if let Some(m) = &l.mask {
            l.mask = Some(Arc::new(m.flipped_h()));
        }
    }
    doc.selection = None;
    let w = doc.width as i32;
    crate::slice::transform_all(doc, |r| IRect::new(w - r.x - r.w, r.y, r.w, r.h), |x, y| (w - x, y));
    let wf = w as f32;
    crate::smart::map_all(doc, |p| Pt::new(wf - p.x, p.y), None);
}

pub fn flip_vertical(doc: &mut DocState) {
    // The cell grid can't follow a canvas change: tilemaps become pixels.
    crate::tilemap::detach_all(doc);
    crate::vector::detach_all(doc);
    crate::text::detach_all(doc);
    doc.sync_cels();
    let (nf, cur) = (doc.frames.len(), doc.frame);
    for l in &mut doc.layers {
        transform_frames(l, nf, cur, |r| r.flipped_v());
        if let Some(m) = &l.mask {
            l.mask = Some(Arc::new(m.flipped_v()));
        }
    }
    doc.selection = None;
    let h = doc.height as i32;
    crate::slice::transform_all(doc, |r| IRect::new(r.x, h - r.y - r.h, r.w, r.h), |x, y| (x, h - y));
    let hf = h as f32;
    crate::smart::map_all(doc, |p| Pt::new(p.x, hf - p.y), None);
}

/// Rotate the whole canvas by `times` × 90° clockwise.
pub fn rotate_canvas(doc: &mut DocState, times: u32) {
    // The cell grid can't follow a canvas change: tilemaps become pixels.
    crate::tilemap::detach_all(doc);
    crate::vector::detach_all(doc);
    crate::text::detach_all(doc);
    doc.sync_cels();
    let (nf, cur) = (doc.frames.len(), doc.frame);
    for l in &mut doc.layers {
        transform_frames(l, nf, cur, |r| r.rotated(times));
        if let Some(m) = &l.mask {
            l.mask = Some(Arc::new(m.rotated(times)));
        }
    }
    let (w, h) = (doc.width as i32, doc.height as i32);
    if times % 2 == 1 {
        std::mem::swap(&mut doc.width, &mut doc.height);
    }
    doc.selection = None;
    // Quarter turns clockwise, in the old canvas's coordinates.
    match times % 4 {
        1 => crate::slice::transform_all(doc, |r| IRect::new(h - r.y - r.h, r.x, r.h, r.w), |x, y| (h - y, x)),
        2 => crate::slice::transform_all(
            doc,
            |r| IRect::new(w - r.x - r.w, h - r.y - r.h, r.w, r.h),
            |x, y| (w - x, h - y),
        ),
        3 => crate::slice::transform_all(doc, |r| IRect::new(r.y, w - r.x - r.w, r.h, r.w), |x, y| (y, w - x)),
        _ => {}
    }
    let (wf, hf) = (w as f32, h as f32);
    match times % 4 {
        1 => crate::smart::map_all(doc, |p| Pt::new(hf - p.y, p.x), None),
        2 => crate::smart::map_all(doc, |p| Pt::new(wf - p.x, hf - p.y), None),
        3 => crate::smart::map_all(doc, |p| Pt::new(p.y, wf - p.x), None),
        _ => {}
    }
}

/// Flip / rotate a single layer in place (content only).
pub fn flip_layer_horizontal(doc: &mut DocState, idx: usize) {
    if doc.layers.get(idx).is_some_and(|l| l.is_smart()) {
        let w = doc.width as f32;
        flip_smart(doc, idx, |p| Pt::new(w - p.x, p.y), |m| m.flipped_h());
        return;
    }
    crate::vector::rasterize(doc, idx);
    crate::text::rasterize(doc, idx);
    if let Some(l) = doc.layers.get_mut(idx) {
        l.raster = l.raster.flipped_h();
        if let Some(m) = &l.mask {
            l.mask = Some(Arc::new(m.flipped_h()));
        }
    }
}
/// A smart object flips its placement (and mask) and redraws.
fn flip_smart(doc: &mut DocState, idx: usize, f: impl Fn(Pt) -> Pt, mask: impl Fn(&Mask) -> Mask) {
    let l = &mut doc.layers[idx];
    if let Some(p) = l.props.smart.as_mut() {
        p.map(f, None);
    }
    if let Some(m) = &l.mask {
        l.mask = Some(Arc::new(mask(m)));
    }
    crate::smart::rerender(doc, idx);
}

pub fn flip_layer_vertical(doc: &mut DocState, idx: usize) {
    if doc.layers.get(idx).is_some_and(|l| l.is_smart()) {
        let h = doc.height as f32;
        flip_smart(doc, idx, |p| Pt::new(p.x, h - p.y), |m| m.flipped_v());
        return;
    }
    crate::vector::rasterize(doc, idx);
    crate::text::rasterize(doc, idx);
    if let Some(l) = doc.layers.get_mut(idx) {
        l.raster = l.raster.flipped_v();
        if let Some(m) = &l.mask {
            l.mask = Some(Arc::new(m.flipped_v()));
        }
    }
}

/// Fill the selection (or whole layer) with a color. Respects selection coverage.
pub fn fill(doc: &mut DocState, layer_idx: usize, color: Rgba8) -> IRect {
    let sel = doc.selection.clone();
    let Some(layer) = doc.layers.get_mut(layer_idx) else { return IRect::EMPTY };
    let alpha_lock = layer.props.alpha_locked;
    let rect = match &sel {
        Some(m) => m.bounds(),
        None => layer.raster.rect(),
    };
    if rect.is_empty() {
        return IRect::EMPTY;
    }
    if sel.is_none() && !alpha_lock {
        layer.raster.fill_rect(rect, color);
        return rect;
    }
    let cf = color.to_f32();
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            let cov = sel.as_ref().map_or(1.0, |m| m.coverage(x, y));
            if cov <= 0.0 {
                continue;
            }
            let o = layer.raster.get_pixel(x, y);
            if alpha_lock {
                if o.a == 0 {
                    continue;
                }
                let of = o.to_f32();
                let k = cov * cf[3];
                let n = [of[0] + (cf[0] - of[0]) * k, of[1] + (cf[1] - of[1]) * k, of[2] + (cf[2] - of[2]) * k, of[3]];
                layer.raster.set_pixel(x, y, Rgba8::from_f32(n));
            } else if cov >= 1.0 {
                layer.raster.set_pixel(x, y, color);
            } else {
                let n = src_over(o.to_f32(), [cf[0], cf[1], cf[2], cf[3] * cov]);
                layer.raster.set_pixel(x, y, Rgba8::from_f32(n));
            }
        }
    }
    rect
}

/// Clear the selection (or whole layer) to transparent.
pub fn clear(doc: &mut DocState, layer_idx: usize) -> IRect {
    let sel = doc.selection.clone();
    let Some(layer) = doc.layers.get_mut(layer_idx) else { return IRect::EMPTY };
    match sel {
        None => {
            let r = layer.raster.rect();
            layer.raster.clear();
            r
        }
        Some(m) => {
            let rect = m.bounds();
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    let cov = m.coverage(x, y);
                    if cov <= 0.0 {
                        continue;
                    }
                    let o = layer.raster.get_pixel(x, y);
                    if o.a == 0 {
                        continue;
                    }
                    let a = (o.a as f32 * (1.0 - cov)).round() as u8;
                    layer.raster.set_pixel(x, y, o.with_alpha(a));
                }
            }
            layer.raster.prune_empty_tiles();
            rect
        }
    }
}

/// Paint-bucket fill from a seed point. `merged` samples the composite instead
/// of the layer when given. Respects the selection.
pub fn bucket_fill(
    doc: &mut DocState,
    layer_idx: usize,
    seed: (i32, i32),
    color: Rgba8,
    tolerance: u8,
    contiguous: bool,
    merged: Option<&Composite>,
) -> IRect {
    let (w, h) = (doc.width, doc.height);
    let region = match merged {
        Some(c) => {
            let sample = |x: i32, y: i32| {
                let p = c.get_premul(x, y);
                // compare premultiplied values; good enough for tolerance matching
                Rgba8::from_array(p)
            };
            Mask::from_flood(w, h, seed, tolerance, contiguous, &sample)
        }
        None => {
            let Some(layer) = doc.layers.get(layer_idx) else { return IRect::EMPTY };
            let r = &layer.raster;
            let sample = |x: i32, y: i32| r.get_pixel(x, y);
            Mask::from_flood(w, h, seed, tolerance, contiguous, &sample)
        }
    };
    if region.is_empty() {
        return IRect::EMPTY;
    }
    let region = match &doc.selection {
        Some(sel) => region.intersect(sel),
        None => region,
    };
    let saved = doc.selection.take();
    doc.selection = Some(Arc::new(region));
    let r = fill(doc, layer_idx, color);
    doc.selection = saved;
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GradientKind {
    #[default]
    Linear,
    Radial,
}

/// Most colors a gradient takes (the Gradient tool's stops).
pub const MAX_GRADIENT_STOPS: usize = 8;

/// Fill the selection (or whole layer) with a two-color gradient.
pub fn gradient_fill(
    doc: &mut DocState,
    layer_idx: usize,
    from: Pt,
    to: Pt,
    start: Rgba8,
    end: Rgba8,
    kind: GradientKind,
) -> IRect {
    gradient_fill_stops(doc, layer_idx, from, to, &[start, end], kind)
}

/// The color `t` (0..=1) of the way along evenly spaced `stops`, blended in
/// straight alpha. No stops is transparent; one is a flat color.
pub fn gradient_color(stops: &[Rgba8], t: f32) -> [f32; 4] {
    match stops {
        [] => [0.0; 4],
        [c] => c.to_f32(),
        _ => {
            let span = (stops.len() - 1) as f32;
            let x = t.clamp(0.0, 1.0) * span;
            let i = (x.floor() as usize).min(stops.len() - 2);
            let f = x - i as f32;
            let (a, b) = (stops[i].to_f32(), stops[i + 1].to_f32());
            std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f)
        }
    }
}

/// Fill the selection (or whole layer) with a gradient through `stops`
/// (evenly spaced, first at `from`, last at `to`).
pub fn gradient_fill_stops(
    doc: &mut DocState,
    layer_idx: usize,
    from: Pt,
    to: Pt,
    stops: &[Rgba8],
    kind: GradientKind,
) -> IRect {
    let sel = doc.selection.clone();
    let Some(layer) = doc.layers.get_mut(layer_idx) else { return IRect::EMPTY };
    let rect = match &sel {
        Some(m) => m.bounds(),
        None => layer.raster.rect(),
    };
    if rect.is_empty() {
        return IRect::EMPTY;
    }
    let alpha_lock = layer.props.alpha_locked;
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len2 = (dx * dx + dy * dy).max(1e-6);
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            let cov = sel.as_ref().map_or(1.0, |m| m.coverage(x, y));
            if cov <= 0.0 {
                continue;
            }
            let px = x as f32 + 0.5 - from.x;
            let py = y as f32 + 0.5 - from.y;
            let t = match kind {
                GradientKind::Linear => (px * dx + py * dy) / len2,
                GradientKind::Radial => ((px * px + py * py) / len2).sqrt(),
            }
            .clamp(0.0, 1.0);
            let mut c = gradient_color(stops, t);
            c[3] *= cov;
            let o = layer.raster.get_pixel(x, y);
            let of = o.to_f32();
            let n = if alpha_lock {
                if o.a == 0 {
                    continue;
                }
                [of[0] + (c[0] - of[0]) * c[3], of[1] + (c[1] - of[1]) * c[3], of[2] + (c[2] - of[2]) * c[3], of[3]]
            } else {
                src_over(of, c)
            };
            layer.raster.set_pixel(x, y, Rgba8::from_f32(n));
        }
    }
    rect
}

/// Pixels lifted off a layer for moving (the Move tool / floating selection).
#[derive(Clone)]
pub struct Floating {
    /// Cropped to the content bounds.
    pub raster: Raster,
    /// Where the raster's origin sat in the layer when lifted.
    pub origin: (i32, i32),
    /// The selection that was lifted, if any (already cropped to bounds).
    pub mask: Option<Mask>,
}

/// Lift the selected pixels (or the whole layer content) off a layer, leaving
/// transparency behind. Returns `None` if there is nothing to move.
pub fn lift(doc: &mut DocState, layer_idx: usize) -> Option<Floating> {
    let sel = doc.selection.clone();
    let layer = doc.layers.get_mut(layer_idx)?;
    match sel {
        None => {
            let b = layer.raster.bounds()?;
            let raster = layer.raster.crop(b);
            layer.raster.fill_rect(b, Rgba8::TRANSPARENT);
            Some(Floating { raster, origin: (b.x, b.y), mask: None })
        }
        Some(m) => {
            let b = m.bounds();
            if b.is_empty() {
                return None;
            }
            let mut raster = Raster::new(b.w as u32, b.h as u32);
            for y in b.y..b.bottom() {
                for x in b.x..b.right() {
                    let cov = m.coverage(x, y);
                    if cov <= 0.0 {
                        continue;
                    }
                    let o = layer.raster.get_pixel(x, y);
                    if o.a == 0 {
                        continue;
                    }
                    let lifted = o.with_alpha((o.a as f32 * cov).round() as u8);
                    raster.set_pixel(x - b.x, y - b.y, lifted);
                    layer.raster.set_pixel(x, y, o.with_alpha((o.a as f32 * (1.0 - cov)).round() as u8));
                }
            }
            layer.raster.prune_empty_tiles();
            let mut mask = Mask::new(b.w as u32, b.h as u32);
            for y in 0..b.h {
                for x in 0..b.w {
                    mask.set(x, y, m.get(x + b.x, y + b.y));
                }
            }
            mask.recompute_bounds();
            Some(Floating { raster, origin: (b.x, b.y), mask: Some(mask) })
        }
    }
}

/// Composite floating pixels back onto `base` at the floating origin + offset,
/// producing the layer raster. `base` is the layer as left by `lift`.
pub fn drop_floating(base: &Raster, floating: &Floating, dx: i32, dy: i32) -> Raster {
    let mut out = base.clone();
    let ox = floating.origin.0 + dx;
    let oy = floating.origin.1 + dy;
    // Pixels dropped past the canvas edge are kept outside it, not clipped.
    let dst = IRect::new(ox, oy, floating.raster.width() as i32, floating.raster.height() as i32);
    let canvas = out.rect();
    for y in dst.y..dst.bottom() {
        for x in dst.x..dst.right() {
            let s = floating.raster.get_pixel(x - ox, y - oy);
            if s.a == 0 {
                continue;
            }
            let on = canvas.contains(x, y);
            let c = if s.a == 255 {
                s
            } else {
                let o = if on { out.get_pixel(x, y) } else { out.get_pixel_any(x, y) };
                Rgba8::from_f32(src_over(o.to_f32(), s.to_f32()))
            };
            if on {
                out.set_pixel(x, y, c);
            } else {
                out.set_pixel_any(x, y, c);
            }
        }
    }
    out
}

/// A 90°-step orientation change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orient {
    /// `times` × 90° clockwise.
    Rotate(u32),
    FlipH,
    FlipV,
}

impl Orient {
    pub fn apply_raster(self, r: &Raster) -> Raster {
        match self {
            Orient::Rotate(t) => r.rotated(t),
            Orient::FlipH => r.flipped_h(),
            Orient::FlipV => r.flipped_v(),
        }
    }

    pub fn apply_mask(self, m: &Mask) -> Mask {
        match self {
            Orient::Rotate(t) => m.rotated(t),
            Orient::FlipH => m.flipped_h(),
            Orient::FlipV => m.flipped_v(),
        }
    }
}

/// Rotate / flip the selected pixels of a layer in place, keeping the block
/// centered on its previous center. The selection follows the pixels.
/// Returns the dirty rect (empty when there was nothing selected).
pub fn orient_selection(doc: &mut DocState, layer_idx: usize, o: Orient) -> IRect {
    if doc.selection.is_none() {
        return IRect::EMPTY;
    }
    let Some(f) = lift(doc, layer_idx) else { return IRect::EMPTY };
    let old = IRect::new(f.origin.0, f.origin.1, f.raster.width() as i32, f.raster.height() as i32);
    let raster = o.apply_raster(&f.raster);
    let mask = f.mask.as_ref().map(|m| o.apply_mask(m));
    // Keep the center fixed (rounding toward the top-left on odd differences).
    let ox = f.origin.0 + (old.w - raster.width() as i32) / 2;
    let oy = f.origin.1 + (old.h - raster.height() as i32) / 2;
    let new = IRect::new(ox, oy, raster.width() as i32, raster.height() as i32);
    let placed = Floating { raster, origin: (ox, oy), mask: None };
    let (w, h) = (doc.width, doc.height);
    let layer = &mut doc.layers[layer_idx];
    layer.raster = drop_floating(&layer.raster, &placed, 0, 0);
    doc.selection = mask.map(|m| Arc::new(m.with_canvas_size(w, h, ox, oy)));
    old.union(&new).intersect(&doc.rect())
}

/// Translate the selection mask along with moved pixels.
pub fn translated_selection(doc: &DocState, dx: i32, dy: i32) -> Option<Arc<Mask>> {
    doc.selection.as_ref().map(|m| Arc::new(m.translated(dx, dy)))
}

/// Apply a per-pixel color function to a layer within the selection.
pub fn adjust<F: Fn(Rgba8) -> Rgba8>(doc: &mut DocState, layer_idx: usize, f: F) -> IRect {
    let sel = doc.selection.clone();
    let Some(layer) = doc.layers.get_mut(layer_idx) else { return IRect::EMPTY };
    let rect = match &sel {
        Some(m) => m.bounds(),
        None => layer.raster.bounds().unwrap_or(IRect::EMPTY),
    };
    if rect.is_empty() {
        return IRect::EMPTY;
    }
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            let o = layer.raster.get_pixel(x, y);
            if o.a == 0 {
                continue;
            }
            let cov = sel.as_ref().map_or(1.0, |m| m.coverage(x, y));
            if cov <= 0.0 {
                continue;
            }
            let n = f(o);
            let out = if cov >= 1.0 {
                n
            } else {
                let (a, b) = (o.to_f32(), n.to_f32());
                Rgba8::from_f32([
                    a[0] + (b[0] - a[0]) * cov,
                    a[1] + (b[1] - a[1]) * cov,
                    a[2] + (b[2] - a[2]) * cov,
                    a[3] + (b[3] - a[3]) * cov,
                ])
            };
            layer.raster.set_pixel(x, y, out);
        }
    }
    rect
}

pub fn invert_colors(doc: &mut DocState, layer_idx: usize) -> IRect {
    adjust(doc, layer_idx, |c| Rgba8::new(255 - c.r, 255 - c.g, 255 - c.b, c.a))
}

pub fn desaturate(doc: &mut DocState, layer_idx: usize) -> IRect {
    adjust(doc, layer_idx, |c| {
        let l = (c.luma() * 255.0).round() as u8;
        Rgba8::new(l, l, l, c.a)
    })
}

/// `brightness` and `contrast` in -1..=1.
pub fn brightness_contrast(doc: &mut DocState, layer_idx: usize, brightness: f32, contrast: f32) -> IRect {
    let k = (1.0 + contrast).max(0.0);
    adjust(doc, layer_idx, |c| {
        let f = c.to_f32();
        let m = |v: f32| ((v - 0.5) * k + 0.5 + brightness).clamp(0.0, 1.0);
        Rgba8::from_f32([m(f[0]), m(f[1]), m(f[2]), f[3]])
    })
}

/// Hue shift in degrees, saturation and value scale factors (1.0 = unchanged).
pub fn hue_saturation(doc: &mut DocState, layer_idx: usize, hue_shift: f32, sat_scale: f32, val_scale: f32) -> IRect {
    adjust(doc, layer_idx, |c| {
        let h = c.to_hsv();
        Hsv::new(h.h + hue_shift, h.s * sat_scale, h.v * val_scale).to_rgba8(c.a)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_follow_canvas_rotation_and_crop() {
        let mut d = DocState::new(10, 6, None);
        d.slices = vec![crate::slice::Slice::new("s", IRect::new(1, 2, 3, 1))];
        rotate_canvas(&mut d, 1);
        assert_eq!(d.slices[0].rect, IRect::new(3, 1, 1, 3));
        crop(&mut d, IRect::new(2, 0, 3, 6));
        assert_eq!(d.slices[0].rect, IRect::new(1, 1, 1, 3));
        flip_horizontal(&mut d);
        assert_eq!(d.slices[0].rect, IRect::new(1, 1, 1, 3));
    }

    #[test]
    fn canvas_ops() {
        let mut d = DocState::new(10, 10, Some(Rgba8::WHITE));
        resize_canvas(&mut d, 20, 20, Anchor::Center);
        assert_eq!((d.width, d.height), (20, 20));
        assert_eq!(d.layers[0].raster.get_pixel(5, 5), Rgba8::WHITE);
        assert_eq!(d.layers[0].raster.get_pixel(0, 0), Rgba8::TRANSPARENT);
        crop(&mut d, IRect::new(5, 5, 10, 10));
        assert_eq!((d.width, d.height), (10, 10));
        assert_eq!(d.layers[0].raster.get_pixel(0, 0), Rgba8::WHITE);
        rotate_canvas(&mut d, 1);
        resize_image(&mut d, 5, 5, ResizeFilter::Bilinear);
        assert_eq!(d.layers[0].raster.get_pixel(2, 2), Rgba8::WHITE);
    }

    /// The whole Ctrl+drag-duplicate path: lift a selection, put the original
    /// pixels back, shift the copy by whole pixels and drop it. Both the
    /// original and the copy must come out bit-identical to what was drawn.
    #[test]
    fn duplicate_drag_is_pixel_perfect() {
        use crate::warp::{self, Mesh};

        let mut d = DocState::new(20, 20, None);
        for y in 0..4 {
            for x in 0..4 {
                d.layers[0].raster.set_pixel(x, y, Rgba8::new(20 * x as u8, 30 * y as u8, 200, 255));
            }
        }
        // A semi-transparent pixel: alpha must survive the round trip too.
        d.layers[0].raster.set_pixel(2, 2, Rgba8::new(10, 250, 40, 128));
        let before = d.layers[0].raster.clone();
        d.selection = Some(Arc::new(Mask::from_rect(20, 20, IRect::new(0, 0, 4, 4))));

        let intact = d.layers[0].raster.clone();
        let lifted = lift(&mut d, 0).unwrap();
        d.layers[0].raster = intact.clone();

        let quad = [Pt::new(9.0, 7.0), Pt::new(13.0, 7.0), Pt::new(13.0, 11.0), Pt::new(9.0, 11.0)];
        let (raster, r) =
            warp::warp_raster(&lifted.raster, &Mesh::from_quad(quad, 1, 1), ResizeFilter::Bilinear, d.rect());
        let out = drop_floating(&intact, &Floating { raster, origin: (r.x, r.y), mask: None }, 0, 0);

        for y in 0..4 {
            for x in 0..4 {
                assert_eq!(out.get_pixel(x, y), before.get_pixel(x, y), "original at {x},{y}");
                assert_eq!(out.get_pixel(x + 9, y + 7), before.get_pixel(x, y), "copy at {x},{y}");
            }
        }
        // Nothing feathered outside the copy.
        assert_eq!(out.get_pixel(8, 7).a, 0);
        assert_eq!(out.get_pixel(13, 11).a, 0);
    }

    #[test]
    fn fills() {
        let mut d = DocState::new(10, 10, None);
        d.selection = Some(Arc::new(Mask::from_rect(10, 10, IRect::new(0, 0, 5, 5))));
        let r = fill(&mut d, 0, Rgba8::BLACK);
        assert_eq!(r, IRect::new(0, 0, 5, 5));
        assert_eq!(d.layers[0].raster.get_pixel(4, 4), Rgba8::BLACK);
        assert_eq!(d.layers[0].raster.get_pixel(5, 5), Rgba8::TRANSPARENT);
        d.selection = None;
        bucket_fill(&mut d, 0, (7, 7), Rgba8::WHITE, 0, true, None);
        assert_eq!(d.layers[0].raster.get_pixel(9, 9), Rgba8::WHITE);
        assert_eq!(d.layers[0].raster.get_pixel(0, 0), Rgba8::BLACK);
        clear(&mut d, 0);
        assert!(d.layers[0].raster.is_empty());
        gradient_fill(
            &mut d,
            0,
            Pt::new(0.0, 0.0),
            Pt::new(10.0, 0.0),
            Rgba8::BLACK,
            Rgba8::WHITE,
            GradientKind::Linear,
        );
        assert!(d.layers[0].raster.get_pixel(9, 0).r > d.layers[0].raster.get_pixel(0, 0).r);
    }

    #[test]
    fn gradient_passes_through_every_stop() {
        let stops = [Rgba8::BLACK, Rgba8::WHITE, Rgba8::new(255, 0, 0, 255)];
        assert_eq!(gradient_color(&stops, 0.0), Rgba8::BLACK.to_f32());
        assert_eq!(gradient_color(&stops, 0.5), Rgba8::WHITE.to_f32());
        assert_eq!(gradient_color(&stops, 1.0), Rgba8::new(255, 0, 0, 255).to_f32());
        let quarter = gradient_color(&stops, 0.25);
        assert!((quarter[0] - 0.5).abs() < 1e-5 && (quarter[2] - 0.5).abs() < 1e-5);
        assert_eq!(gradient_color(&[Rgba8::WHITE], 0.7), Rgba8::WHITE.to_f32());
        assert_eq!(gradient_color(&[], 0.7), [0.0; 4]);

        let mut d = DocState::new(9, 1, None);
        gradient_fill_stops(&mut d, 0, Pt::new(0.0, 0.0), Pt::new(9.0, 0.0), &stops, GradientKind::Linear);
        let mid = d.layers[0].raster.get_pixel(4, 0);
        assert_eq!((mid.r, mid.g, mid.b), (255, 255, 255));
        let last = d.layers[0].raster.get_pixel(8, 0);
        assert!(last.r > 200 && last.g < 60, "{last:?}");
    }

    #[test]
    fn lift_and_drop() {
        let mut d = DocState::new(10, 10, None);
        d.layers[0].raster.fill_rect(IRect::new(0, 0, 3, 3), Rgba8::WHITE);
        let f = lift(&mut d, 0).unwrap();
        assert_eq!(f.origin, (0, 0));
        assert!(d.layers[0].raster.is_empty());
        let moved = drop_floating(&d.layers[0].raster, &f, 4, 4);
        assert_eq!(moved.get_pixel(4, 4), Rgba8::WHITE);
        assert_eq!(moved.get_pixel(0, 0), Rgba8::TRANSPARENT);
    }

    #[test]
    fn orient_selected_block() {
        // A 4×2 white block at (2,2); rotating 90° gives a 2×4 block on the same center.
        let mut d = DocState::new(10, 10, None);
        d.layers[0].raster.fill_rect(IRect::new(2, 2, 4, 2), Rgba8::WHITE);
        d.layers[0].raster.set_pixel(2, 2, Rgba8::BLACK);
        d.selection = Some(Arc::new(Mask::from_rect(10, 10, IRect::new(2, 2, 4, 2))));
        let dirty = orient_selection(&mut d, 0, Orient::Rotate(1));
        assert!(!dirty.is_empty());
        let sel = d.selection.clone().unwrap();
        assert_eq!(sel.bounds(), IRect::new(3, 1, 2, 4));
        // Top-left pixel of the source ends up top-right after a CW turn.
        assert_eq!(d.layers[0].raster.get_pixel(4, 1), Rgba8::BLACK);
        assert_eq!(d.layers[0].raster.get_pixel(2, 2), Rgba8::TRANSPARENT);
        // Flip back and forth is identity on the bounds.
        orient_selection(&mut d, 0, Orient::FlipH);
        assert_eq!(d.selection.clone().unwrap().bounds(), IRect::new(3, 1, 2, 4));
        assert_eq!(d.layers[0].raster.get_pixel(3, 1), Rgba8::BLACK);
    }
}

// ---------------------------------------------------------------------------
// Tileset export

/// Tiled-style flip flags in a tile id.
pub const TILE_FLIP_H: u32 = 0x8000_0000;
pub const TILE_FLIP_V: u32 = 0x4000_0000;

/// A deduplicated tileset cut from an image on a `tile_w × tile_h` grid.
pub struct Tileset {
    /// Unique tiles packed left to right, `columns` per row.
    pub sheet: Raster,
    pub columns: u32,
    pub tile_count: u32,
    /// Grid size of the source in tiles.
    pub map_w: u32,
    pub map_h: u32,
    /// Row-major tile id per cell; `TILE_FLIP_H` / `TILE_FLIP_V` bits mark
    /// a flipped use of the tile when `flips` were folded.
    pub map: Vec<u32>,
}

/// Cut `src` into `tile_w × tile_h` tiles, keep one copy of each distinct
/// tile (also folding horizontal / vertical / both flips when `flips`) and
/// record which tile each cell uses. Partial edge tiles are padded with
/// transparency. The empty tile, if any, is id 0.
pub fn build_tileset(src: &Raster, tile_w: u32, tile_h: u32, flips: bool) -> Tileset {
    use std::collections::HashMap;
    let (tw, th) = (tile_w.max(1), tile_h.max(1));
    let map_w = src.width().div_ceil(tw);
    let map_h = src.height().div_ceil(th);
    let mut tiles: Vec<Raster> = Vec::new();
    let mut seen: HashMap<Vec<u8>, u32> = HashMap::new();
    // Reserve id 0 for the fully transparent tile so maps read naturally.
    let empty = Raster::new(tw, th);
    seen.insert(empty.to_rgba(), 0);
    tiles.push(empty);
    let mut map = Vec::with_capacity((map_w * map_h) as usize);
    for ty in 0..map_h {
        for tx in 0..map_w {
            let t = src.crop(IRect::new((tx * tw) as i32, (ty * th) as i32, tw as i32, th as i32));
            let key = t.to_rgba();
            if let Some(&id) = seen.get(&key) {
                map.push(id);
                continue;
            }
            if flips {
                let h = t.flipped_h();
                if let Some(&id) = seen.get(&h.to_rgba()) {
                    map.push(id | TILE_FLIP_H);
                    continue;
                }
                let v = t.flipped_v();
                if let Some(&id) = seen.get(&v.to_rgba()) {
                    map.push(id | TILE_FLIP_V);
                    continue;
                }
                if let Some(&id) = seen.get(&h.flipped_v().to_rgba()) {
                    map.push(id | TILE_FLIP_H | TILE_FLIP_V);
                    continue;
                }
            }
            let id = tiles.len() as u32;
            seen.insert(key, id);
            tiles.push(t);
            map.push(id);
        }
    }
    let tile_count = tiles.len() as u32;
    let columns = (tile_count as f32).sqrt().ceil().max(1.0) as u32;
    let rows = tile_count.div_ceil(columns);
    let mut sheet = Raster::new(columns * tw, rows * th);
    for (i, t) in tiles.iter().enumerate() {
        let (cx, cy) = (i as u32 % columns, i as u32 / columns);
        sheet.blit(t, (cx * tw) as i32, (cy * th) as i32, false);
    }
    Tileset { sheet, columns, tile_count, map_w, map_h, map }
}

#[cfg(test)]
mod tileset_tests {
    use super::*;

    #[test]
    fn tileset_dedups_and_folds_flips() {
        let mut r = Raster::new(8, 4);
        // Two 4×4 tiles: the second is the first flipped horizontally.
        r.set_pixel(0, 0, Rgba8::BLACK);
        r.set_pixel(7, 0, Rgba8::BLACK);
        let ts = build_tileset(&r, 4, 4, false);
        assert_eq!(ts.tile_count, 3, "empty + two distinct");
        assert_eq!(ts.map, vec![1, 2]);
        let ts = build_tileset(&r, 4, 4, true);
        assert_eq!(ts.tile_count, 2, "empty + one, the other is its flip");
        assert_eq!(ts.map, vec![1, 1 | TILE_FLIP_H]);
        assert_eq!(ts.sheet.get_pixel(4, 0), Rgba8::BLACK, "tile 1 sits after the empty tile");
        // A blank region maps to the empty tile 0.
        let blank = Raster::new(8, 8);
        let ts = build_tileset(&blank, 4, 4, false);
        assert_eq!(ts.map, vec![0, 0, 0, 0]);
        assert_eq!(ts.tile_count, 1);
    }
}
