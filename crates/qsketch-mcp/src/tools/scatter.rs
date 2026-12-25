//! Wear and surface detail in one call: many small marks placed from a seed (chips, stains, scratches, stitches,
//! copies of a piece), gathering toward edges, and the ragged strip along an edge (rubbed paint, a frayed hem).
//!
//! The same call gives the same picture on any machine: the chances come from a generator of our own, and nothing
//! here asks the system's library for a sine or an exponential, whose last digits differ between systems.

use qsketch_core::blend::src_over;

use super::cover::{soft_points_arg, spline, Cover};
use super::*;

// ---- chance and arithmetic

/// SplitMix64: small, quick, and the same everywhere.
struct Chance(u64);

impl Chance {
    fn new(seed: u32) -> Chance {
        Chance(u64::from(seed).wrapping_mul(0xd1b5_4a32_d192_ed03))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 up to 1.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn between(&mut self, [lo, hi]: [f32; 2]) -> f32 {
        lo + (hi - lo) * self.unit()
    }

    /// -1 to 1.
    fn either(&mut self) -> f32 {
        self.between([-1.0, 1.0])
    }
}

/// The sine and cosine of an angle in degrees, exact at the quarter turns.
fn sin_cos(degrees: f32) -> (f32, f32) {
    let d = degrees.rem_euclid(360.0);
    let q = (d / 90.0).round();
    let r = (d - q * 90.0).to_radians();
    let r2 = r * r;
    let s = r * (1.0 - r2 / 6.0 * (1.0 - r2 / 20.0 * (1.0 - r2 / 42.0)));
    let c = 1.0 - r2 / 2.0 * (1.0 - r2 / 12.0 * (1.0 - r2 / 30.0));
    match q as u32 % 4 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// e to the minus `x`, for `x` of 0 or more: near enough to weigh places by.
fn fade(x: f32) -> f32 {
    let mut v = (1.0 - x / 1024.0).max(0.0);
    for _ in 0..10 {
        v *= v;
    }
    v
}

// ---- schemas

fn coats_prop(what: &str) -> Value {
    json!({"description": format!("{what}. Each is {{\"color\", \"scale\" (default 1), \"shift\": [x, y]}}."), "type": "array", "items": {"type": "object", "properties": {"color": {"type": "string"}, "scale": {"type": "number"}, "shift": {"type": "array", "items": {"type": "number"}}}, "required": ["color"]}})
}

pub(super) fn scatter_schema() -> Value {
    let range = |what: &str| json!({"description": format!("{what}: a number, or [least, most]."), "anyOf": [{"type": "number"}, {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}]});
    schema(
        json!({
            "marks": choice("What to scatter. Default blobs.", &["blobs", "scratches", "dashes", "stamps"]),
            "colors": {"description": "Each mark takes one of these. Give this or \"coats\" (stamps keep their own colors).", "anyOf": [{"type": "string"}, {"type": "array", "items": {"anyOf": [{"type": "string"}, {"type": "integer"}]}}]},
            "coats": coats_prop("In place of \"colors\": all the marks are drawn in the first coat, then all again in the next, at the same places. \"scale\" sizes a blob (a line: its width), \"shift\" moves it, in pixels"),
            "region": ints_prop("Where, as [x, y, width, height]; marks are cut off at it. Default: all that \"within\" or the selection holds, else the canvas", 4),
            "within": {"description": "Only where this layer has pixels, cut off at them: its name or id, or \"below\" (the layer under the one drawn on).", "anyOf": [{"type": "string"}, {"type": "integer"}]},
            "density": {"description": "Marks in each 100 x 100 pixels of the place. Default 8 for blobs, else 4.", "type": "number"},
            "count": whole("In place of \"density\": how many marks.", 1),
            "toward": {"description": "Gather toward an edge, thinning out away from it: top, bottom, left, right (the region's), edges (all four), rim (of what \"within\" holds, or of the selection), or a list. Default: even.", "anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]},
            "falloff": {"description": "With \"toward\": the pixels over which the marks thin to about a third. Smaller hugs the edge more. Default: a tenth of the region's shorter side.", "type": "number"},
            "size": range("Pixels across a blob (default [2, 7], small ones most), or a line's width (scratches [0.8, 1.6], dashes 1.5); stamps: how much larger than the piece (default 1)"),
            "length": range("Scratches (default [8, 40]) and dashes ([5, 7]): pixels long"),
            "angle": range("Degrees clockwise from pointing right. Scratches: their direction (default any). Blobs: which way they are longer (any). Stamps: the turn (none; [0, 360] for any). Dashes: turned from the path (0 runs along it, 90 crosses it)"),
            "path": json!({"description": "Dashes: the line they run along, as [[x, y], [x, y], ...].", "type": "array", "items": {"type": "array", "items": {"type": "number"}}}),
            "curve": yes("Dashes: make the path one smooth line through its points."),
            "gap": range("Dashes: pixels between them. Default [3, 5]"),
            "keep": {"description": "Dashes: the share of them that are there, 0 to 1, for a line worn off here and there. Default 1.", "type": "number"},
            "from": layer_prop("Stamps: the layer to copy from"),
            "piece": ints_prop("Stamps: what to copy, as [x, y, width, height]. Default: all that \"from\" holds", 4),
            "smooth": yes("Soft edges (the default). false: whole pixels only, for pixel art."),
            "seed": whole("Which scattering: the same call with the same seed draws the same. Default 1.", 0),
            "layers": layers_prop("Where to draw"),
            "frame": frame_prop("Which frames"),
        }),
        &[],
    )
}

pub(super) fn ragged_edge_schema() -> Value {
    schema(
        json!({
            "side": {"description": "Which sides of the region: top, bottom, left, right, edges (all four), or a list. Give this or \"path\".", "anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]},
            "region": ints_prop("The panel, as [x, y, width, height]; nothing is drawn outside it. Default: the canvas", 4),
            "path": json!({"description": "In place of \"side\": the line the edge runs along, as [[x, y], ...].", "type": "array", "items": {"type": "array", "items": {"type": "number"}}}),
            "inward": {"description": "With \"path\": a point [x, y] on the side of it the strip goes to. Left out, the strip lies across the path and both its sides wander.", "type": "array", "items": {"type": "number"}},
            "curve": yes("Make the path one smooth line through its points."),
            "color": color_prop("The strip's color (\"transparent\" cuts away)"),
            "coats": coats_prop("In place of \"color\": the strip drawn once a coat, \"scale\" being its share of the depth (wide rim first, narrower metal after)"),
            "depth": {"description": "How far in it reaches, in pixels: [least, most] it wanders between, or one number for a straight edge. Default [2, 7].", "anyOf": [{"type": "number"}, {"type": "array", "items": {"type": "number"}}]},
            "step": {"description": "Pixels between one jag and the next. Default 7.", "type": "number"},
            "threads": {"description": "The share of jags that leave a thread hanging out to the edge, 0 to 1 (0.15 frays cloth). Default 0.", "type": "number"},
            "tears": {"description": "Deep rips, as [[where along the edge 0 to 1 (left to right, top to bottom), depth, width], ...].", "type": "array", "items": {"type": "array", "items": {"type": "number"}}},
            "smooth": yes("Soft edges (the default). false: whole pixels only, for pixel art."),
            "seed": whole("Which raggedness: the same call with the same seed draws the same. Default 1.", 0),
            "layers": layers_prop("Where to draw"),
            "frame": frame_prop("Which frames"),
        }),
        &[],
    )
}

// ---- arguments

const KINDS: [&str; 4] = ["blobs", "scratches", "dashes", "stamps"];
const SIDE_NAMES: [&str; 4] = ["top", "bottom", "left", "right"];

/// The most marks a call places.
const MOST: usize = 20_000;

/// A number, or `[least, most]`.
fn range_arg(a: &Args, key: &str, lo: f32, hi: f32) -> Result<Option<[f32; 2]>> {
    let Some(v) = a.get(key) else { return Ok(None) };
    let list = match v {
        Value::Array(_) => numbers(v),
        Value::String(t) if t.contains(',') => numbers(v),
        _ => a.num(key)?.map(|n| vec![n, n]),
    };
    match list.as_deref() {
        Some(&[x, y]) if x <= y && x >= f64::from(lo) && y <= f64::from(hi) => Ok(Some([x as f32, y as f32])),
        _ => bail!("{key:?} is a number or [least, most], from {lo} to {hi}, not {v}"),
    }
}

/// One drawing of the marks: every mark in this color, then every mark in the next coat's.
#[derive(Clone, Copy)]
struct Coat {
    /// None: each mark takes its own of `colors`.
    color: Option<Rgba8>,
    scale: f32,
    shift: (f32, f32),
}

const PLAIN: Coat = Coat { color: None, scale: 1.0, shift: (0.0, 0.0) };

fn coats_arg(s: &mut Session, a: &Args) -> Result<Option<Vec<Coat>>> {
    let Some(v) = a.get("coats") else { return Ok(None) };
    let bad = || {
        anyhow!("\"coats\" is a list of 1 to 8, as [{{\"color\": \"#777\", \"scale\": 0.6, \"shift\": [1, 1]}}, ...]")
    };
    let list = v.as_array().filter(|l| (1..=8).contains(&l.len())).ok_or_else(bad)?;
    let mut out = Vec::new();
    for c in list {
        let map = c.as_object().ok_or_else(bad)?;
        let known = ["color", "scale", "shift"];
        if let Some(k) = map.keys().find(|k| !known.contains(&k.as_str())) {
            bail!("a coat has no {k:?}{}", crate::session::meant(k, &known));
        }
        let c = Args { map, tool: "a coat" };
        let color = c.color(s, "color")?.ok_or_else(|| anyhow!("every coat needs a \"color\""))?;
        let scale = c.num("scale")?.unwrap_or(1.0);
        if !(0.05..=8.0).contains(&scale) {
            bail!("a coat's \"scale\" is from 0.05 to 8 (1 is the mark's own size), not {scale}");
        }
        let shift = match c.get("shift") {
            None => (0.0, 0.0),
            Some(v) => match numbers(v).as_deref() {
                Some(&[x, y]) if x.abs() <= 256.0 && y.abs() <= 256.0 => (x as f32, y as f32),
                _ => bail!("a coat's \"shift\" is [x, y] in pixels, not {v}"),
            },
        };
        out.push(Coat { color: Some(color), scale: scale as f32, shift });
    }
    Ok(Some(out))
}

/// The sides an argument names, and whether it names the rim of the shape.
fn sides_arg(a: &Args, key: &str, rim: bool) -> Result<(Vec<&'static str>, bool)> {
    let Some(v) = a.get(key) else { return Ok((Vec::new(), false)) };
    let words = if rim { "top, bottom, left, right, edges, rim" } else { "top, bottom, left, right, edges" };
    let bad = || anyhow!("{key:?} is one of {words}, or a list of them, not {v}");
    let list = match v {
        Value::Array(l) if !l.is_empty() => l.iter().collect(),
        v => vec![v],
    };
    let (mut sides, mut round) = (Vec::new(), false);
    for w in list {
        match w.as_str().ok_or_else(bad)? {
            "edges" => sides.extend(SIDE_NAMES),
            "rim" if rim => round = true,
            w => sides.push(*SIDE_NAMES.iter().find(|n| **n == w).ok_or_else(bad)?),
        }
    }
    sides.sort_unstable();
    sides.dedup();
    Ok((sides, round))
}

// ---- where

/// Which layer `within` means for the one being drawn on: a name or id, or "below".
fn within_of(s: &Session, v: &Value, on: usize) -> Result<usize> {
    let d = s.state();
    let called = d.layers.iter().any(|l| l.name() == "below");
    if v.as_str() == Some("below") && !called {
        let parent = d.layers[on].props.parent;
        return (0..on).rev().find(|&k| d.layers[k].props.parent == parent).ok_or_else(|| {
            anyhow!("there is no layer below {:?}: name the one to stay \"within\"", d.layers[on].name())
        });
    }
    match s.layers(v)?.as_slice() {
        [i] => Ok(*i),
        many => bail!("\"within\" is one layer, and {v} names {}", many.len()),
    }
}

/// What layer `i` holds in the frame shown, as coverage: its own pixels, whatever its opacity.
fn held(d: &DocState, i: usize) -> Mask {
    let flat;
    let r = if d.layers[i].owns_pixels() {
        &d.layers[i].raster
    } else {
        flat = qsketch_core::composite::flatten(&alone(d, i));
        &flat
    };
    let mut m = Mask::new(d.width, d.height);
    if let Some(b) = r.bounds() {
        b.intersect(&d.rect()).iter().for_each(|(x, y)| m.set(x, y, r.get_pixel(x, y).a));
        m.recompute_bounds();
    }
    m
}

/// How far each pixel of `shape` is from where it ends (the canvas's edge ends it too), by a two-pass chamfer.
fn depths(shape: &Mask) -> Vec<f32> {
    let (w, h) = (shape.width() as usize, shape.height() as usize);
    let mut far: Vec<f32> = shape.data().iter().map(|&v| if v < 128 { 0.0 } else { f32::MAX }).collect();
    let diagonal = std::f32::consts::SQRT_2;
    for back in [false, true] {
        for k in 0..w * h {
            let i = if back { w * h - 1 - k } else { k };
            if far[i] == 0.0 {
                continue;
            }
            // (the neighbors already passed, seen from the way this pass goes)
            let (x, y) = (k % w, k / w);
            let get = |dx: isize, dy: usize| {
                let (nx, ny) = (x as isize + dx, y as isize - dy as isize);
                if nx < 0 || nx >= w as isize || ny < 0 {
                    return 0.0;
                }
                let j = ny as usize * w + nx as usize;
                far[if back { w * h - 1 - j } else { j }]
            };
            let near = (get(-1, 0) + 1.0).min(get(0, 1) + 1.0).min(get(-1, 1) + diagonal).min(get(1, 1) + diagonal);
            far[i] = far[i].min(near);
        }
    }
    far
}

/// Where marks may go and be seen.
struct Area {
    /// What the marks are cut to: the region, and what `within` holds.
    clip: Mask,
    /// Places a mark may start at: the pixel, the weight of all up to it, how near the edge it is (1 at it, to 0).
    places: Vec<(i32, i32, f64, f32)>,
}

struct Where {
    region: Option<IRect>,
    sides: Vec<&'static str>,
    rim: bool,
    falloff: Option<f32>,
}

impl Where {
    fn area(&self, d: &DocState, within: Option<usize>) -> Result<Area> {
        let shape = within.map(|w| held(d, w));
        let around = shape.as_ref().map(Mask::bounds).or_else(|| d.selection.as_ref().map(|m| m.bounds()));
        let region = self.region.unwrap_or_else(|| around.unwrap_or_else(|| d.rect()));
        let on = region.intersect(&d.rect());
        let mut clip = Mask::from_rect(d.width, d.height, on);
        if let Some(m) = &shape {
            clip = clip.intersect(m);
        }
        let rim = match (self.rim, shape.as_ref(), d.selection.as_deref()) {
            (false, ..) => None,
            (true, Some(m), _) | (true, None, Some(m)) => Some(depths(m)),
            _ => bail!("\"rim\" is the edge of a shape: name its layer in \"within\", or select it (\"edges\" is the region's sides)"),
        };
        let falloff = self.falloff.unwrap_or_else(|| (region.w.min(region.h) as f32 / 10.0).max(2.0));
        let gather = rim.is_some() || !self.sides.is_empty();
        let (mut places, mut sum) = (Vec::new(), 0.0f64);
        for (x, y) in on.iter() {
            if clip.get(x, y) < 128 || d.selection.as_ref().is_some_and(|m| m.get(x, y) < 128) {
                continue;
            }
            let mut near = 0.0;
            if gather {
                let mut far = rim.as_ref().map_or(f32::MAX, |r| r[(y * d.width as i32 + x) as usize] - 1.0);
                for side in &self.sides {
                    far = far.min(match *side {
                        "top" => (y - region.y) as f32,
                        "bottom" => (region.bottom() - 1 - y) as f32,
                        "left" => (x - region.x) as f32,
                        _ => (region.right() - 1 - x) as f32,
                    });
                }
                near = fade(far.max(0.0) / falloff);
            }
            sum += if gather { f64::from(near) } else { 1.0 };
            places.push((x, y, sum, near));
        }
        if places.is_empty() || sum <= 0.0 {
            bail!("there is nowhere for marks to go: \"region\", \"within\" and the selection leave no pixels");
        }
        Ok(Area { clip, places })
    }
}

impl Area {
    /// A place by its weight, anywhere within its pixel.
    fn pick(&self, r: &mut Chance) -> (Pt, f32) {
        let total = self.places.last().map_or(0.0, |p| p.2);
        let at = f64::from(r.unit()) * total;
        let i = self.places.partition_point(|p| p.2 <= at).min(self.places.len() - 1);
        let (x, y, _, near) = self.places[i];
        (Pt::new(x as f32 + r.unit() - 0.5, y as f32 + r.unit() - 0.5), near)
    }
}

// ---- painting

/// The covers of one coat, a color each, so that many marks are filled once.
struct Inks {
    covers: Vec<(Rgba8, Cover)>,
}

impl Inks {
    fn new() -> Inks {
        Inks { covers: Vec::new() }
    }

    fn of(&mut self, color: Rgba8, d: &DocState) -> &mut Cover {
        let k = self.covers.iter().position(|(c, _)| *c == color).unwrap_or_else(|| {
            self.covers.push((color, Cover::new(d.width, d.height)));
            self.covers.len() - 1
        });
        &mut self.covers[k].1
    }

    /// Fills what was gathered, within `clip` and the selection. Answers where it fell.
    fn paint(self, d: &mut DocState, layer: usize, clip: &Mask, smooth: bool) -> IRect {
        let mut at = IRect::EMPTY;
        for (color, cover) in self.covers {
            let mut mask = cover.finish();
            if !smooth {
                mask = hardened(&mask);
            }
            let mask = mask.intersect(clip);
            let selection = d.selection.take();
            let within = match &selection {
                Some(sel) => mask.intersect(sel),
                None => mask,
            };
            if !within.is_empty() {
                let b = within.bounds();
                at = if at.is_empty() { b } else { at.union(&b) };
                d.selection = Some(Arc::new(within));
                // (see-through cuts away as much as it covers, where filling with it would leave soft edges be)
                if color.a == 0 {
                    ops::clear(d, layer);
                } else {
                    ops::fill(d, layer, color);
                    d.layers[layer].raster.prune_empty_tiles();
                }
            }
            d.selection = selection;
        }
        at
    }
}

/// Every pixel wholly or not at all.
fn hardened(m: &Mask) -> Mask {
    let mut out = Mask::new(m.width(), m.height());
    m.bounds().iter().filter(|&(x, y)| m.get(x, y) >= 128).for_each(|(x, y)| out.set(x, y, 255));
    out.recompute_bounds();
    out
}

/// A line along a path of points, measured.
struct Path {
    points: Vec<Pt>,
    /// How far along each point lies.
    at: Vec<f32>,
}

impl Path {
    fn new(mut points: Vec<Pt>) -> Path {
        points.dedup_by(|a, b| a.dist(*b) < 1e-3);
        let mut gone = 0.0;
        let at = points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                gone += if i > 0 { points[i - 1].dist(*p) } else { 0.0 };
                gone
            })
            .collect();
        Path { points, at }
    }

    fn long(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// The point `s` along it.
    fn point(&self, s: f32) -> Pt {
        let i = self.at.partition_point(|&a| a <= s).clamp(1, self.points.len() - 1);
        let step = self.at[i] - self.at[i - 1];
        let t = ((s - self.at[i - 1]) / step).clamp(0.0, 1.0);
        self.points[i - 1].lerp(self.points[i], t)
    }

    /// Which way it runs about `s`, a step of one: over `reach` to either side, so that a corner is turned gently.
    fn way(&self, s: f32, reach: f32) -> (f32, f32) {
        let (a, b) = (self.point((s - reach).max(0.0)), self.point((s + reach).min(self.long())));
        let long = a.dist(b).max(1e-6);
        ((b.x - a.x) / long, (b.y - a.y) / long)
    }

    /// The points from `from` to `to` along it, the corners between them too.
    fn part(&self, from: f32, to: f32) -> Vec<Pt> {
        let corners = self.points.iter().zip(&self.at).filter(|(_, &s)| s > from && s < to);
        let mut out = vec![self.point(from)];
        out.extend(corners.map(|(p, _)| *p));
        out.push(self.point(to));
        out
    }
}

/// A path argument of two points or more, joined straight, or with `curve` as one smooth line.
fn path_arg(a: &Args, curve: bool) -> Result<Path> {
    let points = soft_points_arg(a, "path")?;
    if points.len() > 4096 {
        bail!("\"path\" has too many points: {}", points.len());
    }
    let rough: f32 = points.windows(2).map(|p| p[0].dist(p[1])).sum();
    if rough > 200_000.0 {
        bail!("\"path\" is too long: {rough:.0} pixels");
    }
    let path = Path::new(if curve && points.len() > 2 { spline(&points) } else { points });
    if path.points.len() < 2 {
        bail!("\"path\" is two different points or more, as [[x, y], [x, y]]");
    }
    Ok(path)
}

// ---- copies

/// A piece turned and sized about its middle and laid on `layer` at `to`, what is see-through of it left as it was.
#[allow(clippy::too_many_arguments)]
fn lay(
    d: &mut DocState,
    layer: usize,
    clip: &Mask,
    piece: &Raster,
    to: Pt,
    scale: f32,
    turn: f32,
    smooth: bool,
) -> IRect {
    let (pw, ph) = (piece.width() as f32, piece.height() as f32);
    let (sin, cos) = sin_cos(turn);
    // (hard copies land on whole pixels, or a piece of odd and even sides would come out uneven)
    let to = if smooth {
        to
    } else {
        let (w, h) = if (turn / 90.0).round() as i32 % 2 == 0 { (pw, ph) } else { (ph, pw) };
        let whole = |c: f32, size: f32| (c - (size * scale - 1.0) / 2.0).round() + (size * scale - 1.0) / 2.0;
        Pt::new(whole(to.x, w), whole(to.y, h))
    };
    let reach_x = (pw * cos.abs() + ph * sin.abs()) * scale / 2.0 + 1.0;
    let reach_y = (pw * sin.abs() + ph * cos.abs()) * scale / 2.0 + 1.0;
    let (x0, y0) = ((to.x - reach_x).floor() as i32, (to.y - reach_y).floor() as i32);
    let (x1, y1) = ((to.x + reach_x).ceil() as i32, (to.y + reach_y).ceil() as i32);
    let on = IRect::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1).intersect(&d.rect());
    let selection = d.selection.clone();
    let l = &mut d.layers[layer];
    let locked = l.props.alpha_locked;
    // a pixel of the piece, its color weighed by how solid it is
    let texel = |x: f32, y: f32| {
        let c = piece.get_pixel(x as i32, y as i32);
        let [r, g, b, a] = if x < 0.0 || y < 0.0 || x >= pw || y >= ph { [0.0; 4] } else { c.to_f32() };
        [r * a, g * a, b * a, a]
    };
    let (mut fell, mut lo, mut hi) = (false, (i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
    for (x, y) in on.iter() {
        let cover = clip.coverage(x, y) * selection.as_ref().map_or(1.0, |m| m.coverage(x, y));
        if cover <= 0.0 {
            continue;
        }
        let (dx, dy) = (x as f32 - to.x, y as f32 - to.y);
        // (back through the turn and the size to the piece's own pixels, whose middles are at halves)
        let u = (dx * cos + dy * sin) / scale + pw / 2.0;
        let v = (dy * cos - dx * sin) / scale + ph / 2.0;
        let [r, g, b, a] = if smooth {
            let (u, v) = (u - 0.5, v - 0.5);
            let (i, j) = (u.floor(), v.floor());
            let (fx, fy) = (u - i, v - j);
            let mix = |p: [f32; 4], q: [f32; 4], t: f32| std::array::from_fn(|k| p[k] + (q[k] - p[k]) * t);
            let top: [f32; 4] = mix(texel(i, j), texel(i + 1.0, j), fx);
            mix(top, mix(texel(i, j + 1.0), texel(i + 1.0, j + 1.0), fx), fy)
        } else {
            // (a hair past the middle, so that ties fall the same way)
            texel((u + 1e-3).floor(), (v + 1e-3).floor())
        };
        if a <= 1.0 / 512.0 {
            continue;
        }
        let old = l.raster.get_pixel(x, y);
        if locked && old.a == 0 {
            continue;
        }
        let new = Rgba8::from_f32(src_over(old.to_f32(), [r / a, g / a, b / a, a * cover]));
        l.raster.set_pixel(x, y, if locked { new.with_alpha(old.a) } else { new });
        fell = true;
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    }
    if fell {
        IRect::new(lo.0, lo.1, hi.0 - lo.0 + 1, hi.1 - lo.1 + 1)
    } else {
        IRect::EMPTY
    }
}

/// The piece of a layer that stamps copy, as `stamp` takes one.
fn piece_arg(s: &Session, a: &Args) -> Result<Raster> {
    let from = s.layer(a, "from")?;
    let d = s.state();
    let flat = qsketch_core::composite::flatten(&alone(d, from));
    let region = match rect_arg(a, "piece")? {
        Some(r) => Some(r.intersect(&d.rect())),
        None => flat.bounds().map(|b| b.intersect(&d.rect())),
    };
    let name = d.layers[from].name();
    let region = region.filter(|r| !r.is_empty()).ok_or_else(|| anyhow!("{name:?} has nothing to copy"))?;
    let piece = if d.layers[from].owns_pixels() { d.layers[from].raster.crop(region) } else { flat.crop(region) };
    if piece.bounds().is_none() {
        bail!("there is nothing in {} of {name:?} to copy", rect_said(region));
    }
    Ok(piece)
}

// ---- scatter

/// A mark, before any coat draws it.
struct Mark {
    at: Pt,
    color: usize,
    shape: Shape,
}

enum Shape {
    /// The corners, from the middle.
    Blob(Vec<(f32, f32)>),
    /// Points from the middle, and how wide it is at each end.
    Line(Vec<Pt>, f32, f32),
    /// Its size and turn.
    Copy(f32, f32),
}

struct Marks {
    kind: &'static str,
    size: [f32; 2],
    length: [f32; 2],
    angle: Option<[f32; 2]>,
    count: Option<usize>,
    density: f32,
}

impl Marks {
    /// The marks scattered over `area`.
    fn scattered(&self, area: &Area, r: &mut Chance, colors: usize) -> Result<Vec<Mark>> {
        let n = match self.count {
            Some(n) => n,
            None => ((area.places.len() as f32 * self.density / 10_000.0).round() as usize).max(1),
        };
        if n > MOST {
            bail!("that is {n} marks, and {MOST} are the most at once: lower \"density\", or give a \"count\"");
        }
        let gathered = area.places.iter().any(|p| p.3 > 0.0);
        Ok((0..n)
            .map(|_| {
                let (at, near) = area.pick(r);
                let color = (r.next() % colors.max(1) as u64) as usize;
                // (where they gather they are a little larger too, as what is knocked most loses the most)
                let grown = if gathered { 0.8 + 0.45 * near } else { 1.0 };
                let shape = match self.kind {
                    "blobs" => {
                        // (many small ones and few large)
                        let t = r.unit();
                        let across = (self.size[0] + (self.size[1] - self.size[0]) * t * t) * grown;
                        Shape::Blob(self.blob(r, across / 2.0))
                    }
                    "scratches" => {
                        let long = r.between(self.length);
                        let (sin, cos) = sin_cos(r.between(self.angle.unwrap_or([0.0, 180.0])));
                        let way = if r.unit() < 0.5 { 0.5 } else { -0.5 };
                        let (ex, ey) = (cos * long * way, sin * long * way);
                        let bend = r.either() * long * 0.07;
                        let points = [Pt::new(-ex, -ey), Pt::new(-sin * bend, cos * bend), Pt::new(ex, ey)];
                        let wide = r.between(self.size);
                        Shape::Line(spline(&points), wide, wide * 0.25)
                    }
                    _ => Shape::Copy(r.between(self.size) * grown.min(1.0), r.between(self.angle.unwrap_or([0.0; 2]))),
                };
                Mark { at, color, shape }
            })
            .collect())
    }

    /// The corners of a ragged spot of this radius.
    fn blob(&self, r: &mut Chance, radius: f32) -> Vec<(f32, f32)> {
        let n = (7 + (radius / 1.5) as usize).min(28);
        let long = r.between([1.0, 1.7]).sqrt();
        let (ls, lc) = sin_cos(r.between(self.angle.unwrap_or([0.0, 180.0])));
        let start = r.unit() * 360.0;
        (0..n)
            .map(|k| {
                let (sin, cos) = sin_cos(start + 360.0 * (k as f32 + r.either() * 0.3) / n as f32);
                let out = radius * (1.0 + r.either() * 0.45);
                let (x, y) = (cos * out * long, sin * out / long);
                (x * lc - y * ls, x * ls + y * lc)
            })
            .collect()
    }

    /// Dashes along `path`, one after another.
    fn dashed(&self, path: &Path, gap: [f32; 2], keep: f32, r: &mut Chance, colors: usize) -> Result<Vec<Mark>> {
        let turn = self.angle.unwrap_or([0.0; 2]);
        let mut out = Vec::new();
        let mut s = r.between(gap) / 2.0;
        let mut tried = 0;
        while s < path.long() {
            let long = r.between(self.length);
            let (here, color, wide) = (r.unit(), r.next(), r.between(self.size));
            let way = r.between(turn);
            let to = (s + long).min(path.long());
            if here < keep {
                let middle = path.point((s + to) / 2.0);
                let points = if turn == [0.0; 2] {
                    path.part(s, to).iter().map(|p| Pt::new(p.x - middle.x, p.y - middle.y)).collect()
                } else {
                    // (turned from the way the path runs: 90 crosses it)
                    let (tx, ty) = path.way((s + to) / 2.0, 1.0);
                    let (sin, cos) = sin_cos(way);
                    let (ex, ey) = ((tx * cos - ty * sin) * long / 2.0, (tx * sin + ty * cos) * long / 2.0);
                    vec![Pt::new(-ex, -ey), Pt::new(ex, ey)]
                };
                let color = (color % colors.max(1) as u64) as usize;
                out.push(Mark { at: middle, color, shape: Shape::Line(points, wide, wide) });
            }
            s = to + r.between(gap);
            tried += 1;
            if tried > MOST {
                bail!("that is more than {MOST} dashes: make \"length\" or \"gap\" larger");
            }
        }
        Ok(out)
    }
}

/// Draws one coat of the marks into its covers.
fn draw_coat(inks: &mut Inks, d: &DocState, marks: &[Mark], coat: Coat, colors: &[Rgba8], smooth: bool) {
    for m in marks {
        let color = coat.color.unwrap_or_else(|| colors[m.color]);
        let mut at = Pt::new(m.at.x + coat.shift.0, m.at.y + coat.shift.1);
        // (hard marks start on whole pixels, so that small ones do not fall between them)
        if !smooth {
            at = Pt::new(at.x.round(), at.y.round());
        }
        let put = |p: &Pt| Pt::new(at.x + p.x * coat.scale, at.y + p.y * coat.scale);
        match &m.shape {
            Shape::Blob(corners) => {
                let points: Vec<Pt> = corners.iter().map(|&(x, y)| put(&Pt::new(x, y))).collect();
                let cover = inks.of(color, d);
                cover.polygon(&points);
                // (a spot too small to fill a pixel still shows as a speck)
                let wide = points.iter().map(|p| p.dist(at)).fold(0.0, f32::max);
                if wide < 1.0 {
                    cover.line(&[at, at], wide * 1.6, wide * 1.6);
                }
            }
            Shape::Line(points, wide, end) => {
                // (a coat's size changes a line's width; its length stays)
                let points: Vec<Pt> = points.iter().map(|p| Pt::new(at.x + p.x, at.y + p.y)).collect();
                let least = if smooth { 0.0 } else { 1.0 };
                inks.of(color, d).line(&points, (wide * coat.scale).max(least), (end * coat.scale).max(least));
            }
            Shape::Copy(..) => {}
        }
    }
}

pub(super) fn scatter(s: &mut Session, a: &Args) -> Result<Reply> {
    let kind = a.word("marks", &KINDS)?;
    // each argument, and the kinds that have a use for it
    let only: [(&str, &[&str]); 13] = [
        ("colors", &["blobs", "scratches", "dashes"]),
        ("coats", &["blobs", "scratches", "dashes"]),
        ("count", &["blobs", "scratches", "stamps"]),
        ("density", &["blobs", "scratches", "stamps"]),
        ("toward", &["blobs", "scratches", "stamps"]),
        ("falloff", &["blobs", "scratches", "stamps"]),
        ("length", &["scratches", "dashes"]),
        ("path", &["dashes"]),
        ("gap", &["dashes"]),
        ("from", &["stamps"]),
        ("piece", &["stamps"]),
        ("keep", &["dashes"]),
        ("curve", &["dashes"]),
    ];
    for (key, kinds) in only {
        if a.get(key).is_some() && !kinds.contains(&kind) {
            bail!("{key:?} is for {}, not {kind}", kinds.join(" and "));
        }
    }
    let smooth = a.flag("smooth")?.unwrap_or(true);
    let coats = coats_arg(s, a)?;
    let colors = match a.get("colors") {
        Some(Value::Array(l)) if !l.is_empty() && l.len() <= 16 => {
            l.iter().map(|c| s.color(c)).collect::<Result<Vec<_>>>()?
        }
        Some(v @ (Value::String(_) | Value::Number(_))) => vec![s.color(v)?],
        Some(v) => bail!("\"colors\" is a color, or a list of 1 to 16, not {v}"),
        None => Vec::new(),
    };
    if kind != "stamps" && colors.is_empty() == coats.is_none() {
        bail!(
            "give \"colors\" (each mark takes one of them) or \"coats\" (each mark is drawn once a coat), and not both"
        );
    }
    let (size, length) = match kind {
        "blobs" => ([2.0, 7.0], [1.0, 1.0]),
        "scratches" => ([0.8, 1.6], [8.0, 40.0]),
        "dashes" => ([1.5, 1.5], [5.0, 7.0]),
        _ => ([1.0, 1.0], [1.0, 1.0]),
    };
    let most_size = if kind == "stamps" { 16.0 } else { 512.0 };
    let count_said = a.whole("count", 1, MOST as u32)?;
    let density = a.num("density")?;
    if count_said.is_some() && density.is_some() {
        bail!("give \"count\" or \"density\", not both");
    }
    if density.is_some_and(|v| !(v > 0.0 && v <= 2000.0)) {
        bail!("\"density\" is marks in each 100 x 100 pixels, above 0 and at most 2000");
    }
    let marks = Marks {
        kind,
        size: range_arg(a, "size", 0.05, most_size)?.unwrap_or(size),
        length: range_arg(a, "length", 1.0, 4096.0)?.unwrap_or(length),
        angle: range_arg(a, "angle", -360.0, 360.0)?,
        count: count_said.map(|n| n as usize),
        density: density.map_or(if kind == "blobs" { 8.0 } else { 4.0 }, |v| v as f32),
    };
    let (sides, rim) = sides_arg(a, "toward", true)?;
    let falloff = a.num("falloff")?;
    if falloff.is_some_and(|v| !(v > 0.0 && v <= 100_000.0)) {
        bail!("\"falloff\" is a distance in pixels, above 0");
    }
    if falloff.is_some() && sides.is_empty() && !rim {
        bail!("\"falloff\" says how fast marks thin out away from an edge: name the edge in \"toward\"");
    }
    let place = Where { region: rect_arg(a, "region")?, sides, rim, falloff: falloff.map(|v| v as f32) };
    let path = match kind {
        "dashes" if a.get("path").is_none() => bail!("dashes run along a \"path\", as [[x, y], [x, y]]"),
        "dashes" => Some(path_arg(a, a.on("curve")?)?),
        _ => None,
    };
    let gap = range_arg(a, "gap", 0.0, 4096.0)?.unwrap_or([3.0, 5.0]);
    let keep = a.num("keep")?.unwrap_or(1.0);
    if !(0.0..=1.0).contains(&keep) {
        bail!("\"keep\" is the share of the dashes that are there, 0 to 1, not {keep}");
    }
    let seed = a.whole("seed", 0, u32::MAX)?.unwrap_or(1);
    let piece = if kind == "stamps" { Some(piece_arg(s, a)?) } else { None };
    let coats = coats.unwrap_or_else(|| vec![PLAIN]);
    let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
    if colors.iter().copied().chain(coats.iter().filter_map(|c| c.color)).any(|c| c.a == 0) {
        can_clear(s, &layers)?;
    }
    let within = layers
        .iter()
        .map(|&i| Ok((i, a.get("within").map(|v| within_of(s, v, i)).transpose()?)))
        .collect::<Result<Vec<_>>>()?;
    let (mut made, mut at) = (0, IRect::EMPTY);
    let done = s.each_cel(&layers, &frames, |d, i| {
        let w = within.iter().find(|(k, _)| *k == i).and_then(|(_, w)| *w);
        let area = place.area(d, w)?;
        let mut r = Chance::new(seed);
        let list = match &path {
            Some(path) => marks.dashed(path, gap, keep as f32, &mut r, colors.len())?,
            None => marks.scattered(&area, &mut r, colors.len())?,
        };
        made = list.len();
        let mut join = |b: IRect| {
            if !b.is_empty() {
                at = if at.is_empty() { b } else { at.union(&b) };
            }
        };
        match &piece {
            Some(piece) => {
                for m in &list {
                    if let Shape::Copy(scale, turn) = m.shape {
                        join(lay(d, i, &area.clip, piece, m.at, scale, turn, smooth));
                    }
                }
                d.layers[i].raster.prune_empty_tiles();
            }
            None => {
                for &coat in &coats {
                    let mut inks = Inks::new();
                    draw_coat(&mut inks, d, &list, coat, &colors, smooth);
                    join(inks.paint(d, i, &area.clip, smooth));
                }
            }
        }
        Ok(())
    })?;
    if at.is_empty() {
        bail!("nothing landed: the marks fall outside the canvas, \"region\", \"within\" or the selection");
    }
    let what = match kind {
        "blobs" => "blob",
        "scratches" => "scratch",
        "dashes" => "dash",
        _ => "stamp",
    };
    let many = match (made, what) {
        (1, _) => format!("1 {what}"),
        (n, "scratch" | "dash") => format!("{n} {what}es"),
        (n, _) => format!("{n} {what}s"),
    };
    let in_coats = if coats.len() > 1 { format!(" in {} coats", coats.len()) } else { String::new() };
    let text = format!(
        "Scattered {many}{in_coats} (seed {seed}), within {}{}.\n{}",
        rect_said(at),
        cels_said(done, layers.len()),
        describe_all(s, &layers)
    );
    Ok(Reply::edit("Scatter", text))
}

// ---- the ragged edge

/// How deep the strip is along its line: places along it, and the depth at each.
struct Profile {
    depth: [f32; 2],
    step: f32,
    threads: f32,
    tears: Vec<[f32; 3]>,
}

impl Profile {
    /// A wandering edge over a line `long`: `(along, deep)` from end to end. `out` is how far past the line a thread
    /// reaches, and `corners` are places the line turns.
    fn wander(&self, long: f32, out: f32, corners: &[f32], r: &mut Chance) -> Vec<(f32, f32)> {
        let n = (long / self.step).ceil().max(1.0) as usize;
        let [lo, hi] = self.depth;
        // slow swells, with a quick jag on each step
        let swells: Vec<f32> = (0..=n / 4 + 1).map(|_| r.unit()).collect();
        let base: Vec<(f32, f32)> = (0..=n)
            .map(|k| {
                let (i, t) = (k / 4, (k % 4) as f32 / 4.0);
                let swell = swells[i] + (swells[(i + 1).min(swells.len() - 1)] - swells[i]) * t;
                let v = 0.5 * swell + 0.5 * r.unit();
                let jitter = if k == 0 || k == n { 0.0 } else { r.either() * 0.35 };
                ((k as f32 + jitter) * long / n as f32, lo + (hi - lo) * v)
            })
            .collect();
        let at = |t: f32| {
            let i = base.partition_point(|p| p.0 <= t).clamp(1, base.len() - 1);
            let (a, b) = (base[i - 1], base[i]);
            a.1 + (b.1 - a.1) * ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0)
        };
        let mut places: Vec<f32> = base.iter().map(|p| p.0).collect();
        places.extend(base.windows(2).map(|p| p[0].0 + (p[1].0 - p[0].0) * r.between([0.3, 0.7])));
        places.extend(corners);
        // (a tear is jagged down its flanks too, so it has places close together: more the deeper it goes)
        for &[share, far, wide] in &self.tears {
            let jags = (far / self.step).ceil().clamp(2.0, 64.0) as i32;
            places.extend((-jags..=jags).map(|k| share * long + k as f32 / jags as f32 * wide / 2.0));
        }
        places.retain(|&t| (0.0..=long).contains(&t));
        places.sort_by(f32::total_cmp);
        places.dedup_by(|a, b| (*a - *b).abs() < 0.1);
        let mut out_line = Vec::new();
        let last = places.len() - 1;
        for (k, &t) in places.iter().enumerate() {
            let mut deep = at(t) + r.either() * (hi - lo) * 0.12;
            for &[share, far, wide] in &self.tears {
                let off = (t - share * long).abs() / (wide / 2.0);
                if off < 1.0 {
                    // (narrowing quickly toward its end, as cloth rips)
                    let torn = far * (1.0 - off) * (1.0 - off * 0.25) + r.either() * (far * 0.1).min(self.step);
                    deep = deep.max(torn);
                }
            }
            let deep = deep.max(0.0);
            // (none inside a tear, where one would run its whole depth and split it)
            if k > 0 && k < last && r.unit() < self.threads && deep <= hi * 1.2 {
                // a thread left hanging: the cut steps out to the edge and back
                let lean = r.either() * 1.5;
                out_line.extend([(t - 1.8, deep), (t - 0.6 + lean, -out), (t + 0.4 + lean, -out), (t + 1.8, deep)]);
            } else {
                out_line.push((t, deep));
            }
        }
        out_line
    }
}

/// A line the strip runs along, and the side of it the strip lies on: 1 or -1 of its right hand, or both (None).
struct Run {
    path: Path,
    side: Option<f32>,
}

impl Run {
    /// The strip's outline for a coat `scale` of the depth.
    fn outline(&self, near: &[(f32, f32)], far: &[(f32, f32)], scale: f32, step: f32) -> Vec<Pt> {
        let long = self.path.long();
        let at = |s: f32, deep: f32| {
            let s = s.clamp(0.0, long);
            let (p, (tx, ty)) = (self.path.point(s), self.path.way(s, (step / 2.0).max(1.0)));
            // (past the ends it runs straight on, so that the strip reaches the corner's pixels)
            let past = if s <= 0.0 {
                -0.5
            } else if s >= long {
                0.5
            } else {
                0.0
            };
            Pt::new(p.x + tx * past - ty * deep, p.y + ty * past + tx * deep)
        };
        let deeper = |d: f32| if d > 0.0 { d * scale } else { d };
        match self.side {
            Some(side) => {
                // (from a pixel outside the line, to the wandering side)
                let mut out: Vec<Pt> = near.iter().map(|&(s, d)| at(s, deeper(d) * side)).collect();
                let back = near.iter().rev().map(|&(s, _)| at(s, -side));
                out.extend(back);
                out
            }
            None => {
                let mut out: Vec<Pt> = near.iter().map(|&(s, d)| at(s, deeper(d) / 2.0)).collect();
                out.extend(far.iter().rev().map(|&(s, d)| at(s, -deeper(d) / 2.0)));
                out
            }
        }
    }
}

pub(super) fn ragged_edge(s: &mut Session, a: &Args) -> Result<Reply> {
    let coats = match (a.color(s, "color")?, coats_arg(s, a)?) {
        (Some(color), None) => vec![Coat { color: Some(color), ..PLAIN }],
        (None, Some(coats)) => coats,
        _ => bail!("give \"color\" (\"transparent\" cuts away) or \"coats\", and not both"),
    };
    let smooth = a.flag("smooth")?.unwrap_or(true);
    let region = rect_arg(a, "region")?;
    let (mut sides, _) = sides_arg(a, "side", false)?;
    let has_path = a.get("path").is_some();
    if has_path != sides.is_empty() {
        bail!("say where the edge is: \"side\" of the region (top, bottom, left, right, edges), or a \"path\", and not both");
    }
    let inward = a.get("inward").map(|v| match numbers(v).as_deref() {
        Some(&[x, y]) if x.abs() <= FAR && y.abs() <= FAR => Ok(Pt::new(x as f32, y as f32)),
        _ => Err(anyhow!("\"inward\" is a point [x, y] on the side of the path the strip goes to, not {v}")),
    });
    let inward = inward.transpose()?;
    if inward.is_some() && !has_path {
        bail!("\"inward\" is for a \"path\": a \"side\" goes into the region");
    }
    if a.get("curve").is_some() && !has_path {
        bail!("\"curve\" is for a \"path\"");
    }
    let step = a.num("step")?.unwrap_or(7.0);
    if !(1.0..=1024.0).contains(&step) {
        bail!("\"step\" is how far apart the jags are, 1 to 1024 pixels, not {step}");
    }
    let threads = a.num("threads")?.unwrap_or(0.0);
    if !(0.0..=1.0).contains(&threads) {
        bail!("\"threads\" is the share of jags that leave a thread hanging, 0 to 1, not {threads}");
    }
    let tears = match a.get("tears") {
        None => Vec::new(),
        Some(v) => {
            let bad = || anyhow!("\"tears\" is a list of [share along the edge 0 to 1, depth, width], not {v}");
            let one = |t: &Value| match numbers(t)?.as_slice() {
                &[at, deep, wide]
                    if (0.0..=1.0).contains(&at) && (0.0..=FAR).contains(&deep) && (1.0..=FAR).contains(&wide) =>
                {
                    Some([at as f32, deep as f32, wide as f32])
                }
                _ => None,
            };
            let list = v.as_array().filter(|l| l.len() <= 64).ok_or_else(bad)?;
            list.iter().map(|t| one(t).ok_or_else(bad)).collect::<Result<Vec<_>>>()?
        }
    };
    if (threads > 0.0 || !tears.is_empty()) && has_path && inward.is_none() {
        bail!("\"threads\" and \"tears\" need to know which way is in: give \"inward\" with the \"path\"");
    }
    let profile = Profile {
        depth: range_arg(a, "depth", 0.0, 4096.0)?.unwrap_or([2.0, 7.0]),
        step: step as f32,
        threads: threads as f32,
        tears,
    };
    let seed = a.whole("seed", 0, u32::MAX)?.unwrap_or(1);
    let canvas = s.state().rect();
    let bounds = region.unwrap_or(canvas);
    let curve = a.on("curve")?;
    let mut runs = Vec::new();
    if has_path {
        let path = path_arg(a, curve)?;
        let side = inward.map(|p| {
            // the side of the nearest stretch of it that the point is on
            let stretch = path.points.windows(2).min_by(|a, b| from_line(p, a).total_cmp(&from_line(p, b)));
            stretch.map_or(1.0, |w| {
                let cross = (w[1].x - w[0].x) * (p.y - w[0].y) - (w[1].y - w[0].y) * (p.x - w[0].x);
                if cross < 0.0 {
                    -1.0
                } else {
                    1.0
                }
            })
        });
        runs.push(Run { path, side });
    } else {
        // (the pixels' outer edges, running left to right or top to bottom, as tears are counted)
        let (x0, y0) = (bounds.x as f32 - 0.5, bounds.y as f32 - 0.5);
        let (x1, y1) = (bounds.right() as f32 - 0.5, bounds.bottom() as f32 - 0.5);
        sides.sort_by_key(|w| SIDE_NAMES.iter().position(|n| n == w));
        for side in sides {
            let (a, b, way) = match side {
                "top" => (Pt::new(x0, y0), Pt::new(x1, y0), 1.0),
                "bottom" => (Pt::new(x0, y1), Pt::new(x1, y1), -1.0),
                "left" => (Pt::new(x0, y0), Pt::new(x0, y1), -1.0),
                _ => (Pt::new(x1, y0), Pt::new(x1, y1), 1.0),
            };
            runs.push(Run { path: Path::new(vec![a, b]), side: Some(way) });
        }
    }
    // one shape for all of them, so that where two sides meet is filled once
    let mut r = Chance::new(seed);
    let shapes: Vec<_> = runs
        .iter()
        .map(|run| {
            // (the path's own corners are places of the edge; a smooth line has none)
            let long = run.path.long();
            let corners = if has_path && !curve { &run.path.at[..] } else { &[] };
            let near = profile.wander(long, 1.0, corners, &mut r);
            let far = if run.side.is_none() { profile.wander(long, 0.0, corners, &mut r) } else { Vec::new() };
            (run, near, far)
        })
        .collect();
    let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
    if coats.iter().any(|c| c.color.is_some_and(|c| c.a == 0)) {
        can_clear(s, &layers)?;
    }
    let mut at = IRect::EMPTY;
    let done = s.each_cel(&layers, &frames, |d, i| {
        let clip = Mask::from_rect(d.width, d.height, bounds.intersect(&d.rect()));
        for coat in &coats {
            let mut inks = Inks::new();
            for (run, near, far) in &shapes {
                let points: Vec<Pt> = run
                    .outline(near, far, coat.scale, profile.step)
                    .iter()
                    .map(|p| Pt::new(p.x + coat.shift.0, p.y + coat.shift.1))
                    .collect();
                // (at a path's inner corners the strip laps over itself, and is covered there all the same)
                inks.of(coat.color.unwrap_or(Rgba8::BLACK), d).polygon_wound(&points);
            }
            let b = inks.paint(d, i, &clip, smooth);
            if !b.is_empty() {
                at = if at.is_empty() { b } else { at.union(&b) };
            }
        }
        Ok(())
    })?;
    if at.is_empty() {
        bail!("nothing landed: the edge falls outside the canvas, \"region\" or the selection");
    }
    let cut = coats.iter().all(|c| c.color.is_some_and(|c| c.a == 0));
    let text = format!(
        "{} a ragged edge (seed {seed}), within {}{}.\n{}",
        if cut { "Cut" } else { "Drew" },
        rect_said(at),
        cels_said(done, layers.len()),
        describe_all(s, &layers)
    );
    Ok(Reply::edit("Ragged Edge", text))
}

/// How far `p` is from the straight stretch between two points.
fn from_line(p: Pt, ends: &[Pt]) -> f32 {
    let (a, b) = (ends[0], ends[1]);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    p.dist(a.lerp(b, t))
}
