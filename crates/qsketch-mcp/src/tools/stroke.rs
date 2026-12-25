//! Painting: `stroke`, the app's own brushes along a path, and `draw_shape`'s soft edged shapes (`smooth`).
//!
//! The stroke engine counts from a pixel's corner; these tools count whole numbers as the middles of pixels, so half a
//! pixel is added on the way in.

use std::sync::OnceLock;

use qsketch_core::brush::pixel_snap;
use qsketch_core::tip::{builtin_textures, builtin_tips, TipImage};
use qsketch_core::{BrushSettings, PaintMode, StrokeEngine, StrokeSample};

use super::cover::{soft_points_arg, spline, Cover};
use super::*;

/// The longest the paths of one call may be together, in pixels: past it they would take minutes.
const LONGEST: f32 = 1_000_000.0;

const MODES: [&str; 4] = ["paint", "erase", "smudge", "blur"];

// ---- the schema

fn path_prop(what: &str) -> Value {
    json!({"description": what, "type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 3}})
}

pub(super) fn stroke_schema() -> Value {
    let brushes: Vec<String> = BrushSettings::presets().into_iter().map(|p| p.name).collect();
    let textures = texture_names();
    let least =
        |what: &str, lo: f64, hi: f64| json!({"description": what, "type": "number", "minimum": lo, "maximum": hi});
    schema(
        json!({
            "points": path_prop("One path, as [[x, y], ...] or [[x, y, pressure], ...], pressure 0 to 1. Whole numbers are the middles of pixels; fractions are fine. One point is a dab."),
            "strokes": {"description": "In place of \"points\": many paths, as [[[x, y], ...], [[x, y], ...]], each painted as a stroke of its own, all in one undo step.", "type": "array", "items": path_prop("A path")},
            "straight": yes("Go from point to point in straight lines. Default: a smooth curve through them all."),
            "brush": {"description": "The app's brush to paint with. Default \"Hard Round\" (a firm round brush, soft rimmed); \"Pixel\" is hard edged.", "type": "string", "enum": brushes},
            "color": color_prop("paint: the paint's color"),
            "mode": choice("paint (the default), erase, smudge (drag what is there along) or blur.", &MODES),
            "size": least("The brush's width in pixels. Default: the brush's own.", 1.0, 2000.0),
            "opacity": least("The most one stroke covers, however often it crosses itself; smudge and blur: the strength. Default: the brush's own.", 0.0, 1.0),
            "flow": least("How much each dab lays down, building up toward \"opacity\".", 0.01, 1.0),
            "hardness": least("0 is soft all the way from the middle, 1 has a firm edge.", 0.0, 1.0),
            "spacing": least("The gap between dabs, as a share of the size.", 0.01, 5.0),
            "scatter": least("How far dabs are thrown off the path, in sizes. 0 is none.", 0.0, 5.0),
            "angle": number("The tip's turn in degrees, clockwise: flat and textured tips."),
            "roundness": least("The tip's height against its width: under 1 is a flat, chisel tip.", 0.01, 1.0),
            "texture": {"description": format!("The grain the brush paints through, standing still on the canvas: a name, or \"none\". Default: the brush's own. {}.", list_said(textures)), "type": "string"},
            "texture_scale": least("The grain's size: 1 is its own, 2 twice as large.", 0.1, 8.0),
            "texture_depth": least("How strongly the grain shows.", 0.0, 1.0),
            "texture_invert": yes("Paint where the grain would hold it back."),
            "taper": {"description": "Thin and fade in from the start and out to the end: the share of each path's length that takes, as 0.3, or [start, end] such as [0, 0.6] for a tail.", "anyOf": [{"type": "number", "minimum": 0, "maximum": 1}, {"type": "array", "items": {"type": "number", "minimum": 0, "maximum": 1}, "minItems": 2, "maxItems": 2}]},
            "seed": whole("For a brush with chance in it (scatter, jitter, chalk): the same seed paints the same picture. Default 1.", 0),
            "mirror": mirror_prop(),
            "layers": layers_prop("Where to paint"),
            "frame": frame_prop("Which frames"),
        }),
        &[],
    )
}

// ---- the arguments

/// A number from `lo` to `hi`.
fn within(a: &Args, key: &str, lo: f32, hi: f32) -> Result<Option<f32>> {
    match a.num(key)? {
        None => Ok(None),
        Some(n) if n as f32 >= lo && n as f32 <= hi => Ok(Some(n as f32)),
        Some(n) => bail!("{key:?} is a number from {lo} to {hi}, not {n}"),
    }
}

/// A path as asked for: where it goes, how hard it is pressed there, and whether any point said so.
struct Path {
    points: Vec<Pt>,
    pressure: Vec<f32>,
    pressed: bool,
}

fn path(v: &Value, what: &str) -> Result<Path> {
    let bad = || anyhow!("{what} is a list of points, as [[x, y], ...] or [[x, y, pressure], ...], pressure 0 to 1");
    let list = v.as_array().filter(|l| !l.is_empty()).ok_or_else(bad)?;
    let mut p = Path { points: Vec::new(), pressure: Vec::new(), pressed: false };
    for v in list {
        let n = numbers(v).ok_or_else(bad)?;
        let (x, y, press) = match n.as_slice() {
            [x, y] => (*x, *y, None),
            [x, y, press] if (0.0..=1.0).contains(press) => (*x, *y, Some(*press)),
            _ => return Err(bad()),
        };
        if x.abs() > FAR || y.abs() > FAR {
            return Err(bad());
        }
        p.points.push(Pt::new(x as f32, y as f32));
        p.pressure.push(press.unwrap_or(1.0) as f32);
        p.pressed |= press.is_some();
    }
    Ok(p)
}

fn paths(a: &Args) -> Result<Vec<Path>> {
    match (a.get("points"), a.get("strokes")) {
        (Some(v), None) => Ok(vec![path(v, "\"points\"")?]),
        (None, Some(v)) => {
            let list = v.as_array().filter(|l| !l.is_empty()).ok_or_else(|| {
                anyhow!("\"strokes\" is a list of paths, each a list of points, as [[[x, y], [x, y]], ...]")
            })?;
            list.iter().enumerate().map(|(k, v)| path(v, &format!("path {} of \"strokes\"", k + 1))).collect()
        }
        _ => bail!("give the path as \"points\", or several as \"strokes\": one of the two"),
    }
}

fn taper(a: &Args) -> Result<[f32; 2]> {
    let Some(v) = a.get("taper") else { return Ok([0.0; 2]) };
    let ends = v.as_array().map(|_| numbers(v)).unwrap_or_else(|| a.num("taper").ok().flatten().map(|n| vec![n, n]));
    match ends.as_deref() {
        Some(&[s, e]) if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&e) => Ok([s as f32, e as f32]),
        _ => bail!("\"taper\" is a share of the path from 0 to 1, or [start, end], not {v}"),
    }
}

/// The brush asked for, changed as asked.
fn brush(a: &Args) -> Result<BrushSettings> {
    let presets = BrushSettings::presets();
    let mut b = match a.str("brush")? {
        None => presets[0].clone(),
        Some(name) => match presets.iter().find(|p| p.name.eq_ignore_ascii_case(name)) {
            Some(p) => p.clone(),
            None => {
                bail!(
                    "no brush is called {name:?}; the brushes are: {}",
                    list_said(presets.iter().map(|p| p.name.clone()))
                )
            }
        },
    };
    b.size = within(a, "size", 1.0, 2000.0)?.unwrap_or(b.size);
    b.opacity = within(a, "opacity", 0.0, 1.0)?.unwrap_or(b.opacity);
    b.flow = within(a, "flow", 0.01, 1.0)?.unwrap_or(b.flow);
    b.hardness = within(a, "hardness", 0.0, 1.0)?.unwrap_or(b.hardness);
    b.spacing = within(a, "spacing", 0.01, 5.0)?.unwrap_or(b.spacing);
    b.roundness = within(a, "roundness", 0.01, 1.0)?.unwrap_or(b.roundness);
    // (the app's dial turns the other way)
    if let Some(deg) = a.num("angle")? {
        b.angle = (-deg as f32).rem_euclid(360.0);
    }
    if let Some(far) = within(a, "scatter", 0.0, 5.0)? {
        b.scattering = far > 0.0;
        b.scatter = far;
    }
    if let Some(name) = a.str("texture")? {
        b.texture_enabled = !name.eq_ignore_ascii_case("none");
        if b.texture_enabled {
            b.texture = texture_names()
                .into_iter()
                .find(|n| n.eq_ignore_ascii_case(name))
                .ok_or_else(|| anyhow!("no texture is called {name:?}; they are: {}", list_said(texture_names())))?;
        }
    }
    b.texture_scale = within(a, "texture_scale", 0.1, 8.0)?.unwrap_or(b.texture_scale);
    b.texture_depth = within(a, "texture_depth", 0.0, 1.0)?.unwrap_or(b.texture_depth);
    b.texture_invert = a.flag("texture_invert")?.unwrap_or(b.texture_invert);
    // the path is given, not drawn by hand: nothing is to steady it
    b.smoothing = 0.0;
    b.pressure_taper = 0.0;
    Ok(b)
}

fn texture_names() -> Vec<String> {
    builtin_textures().into_iter().map(|t| t.name).collect()
}

fn library(name: &str, textures: bool) -> Option<Arc<TipImage>> {
    static TIPS: OnceLock<Vec<Arc<TipImage>>> = OnceLock::new();
    static TEXTURES: OnceLock<Vec<Arc<TipImage>>> = OnceLock::new();
    let all = if textures {
        TEXTURES.get_or_init(|| builtin_textures().into_iter().map(Arc::new).collect())
    } else {
        TIPS.get_or_init(|| builtin_tips().into_iter().map(Arc::new).collect())
    };
    all.iter().find(|t| t.name == name).cloned()
}

// ---- the path

fn length(points: &[Pt]) -> f32 {
    points.windows(2).map(|p| p[0].dist(p[1])).sum()
}

/// What the engine is fed for `p`, in this tool's coordinates: the curve through its points (unless `straight`), the
/// pressure going evenly from each to the next and falling off at the ends as `ends` says.
fn samples(p: &Path, straight: bool, [start, end]: [f32; 2]) -> Vec<StrokeSample> {
    // (two points make a straight line either way, and a hard brush walks it best from end to end)
    let line = if straight || p.points.len() < 3 { p.points.clone() } else { spline(&p.points) };
    let mut pressure = vec![p.pressure[0]; line.len()];
    let (mut k, mut from) = (0, 0);
    for j in 1..line.len() {
        // (the curve goes through every point as it is)
        if k + 1 < p.points.len() && line[j] == p.points[k + 1] {
            let (a, b) = (p.pressure[k], p.pressure[k + 1]);
            for (i, pr) in pressure[from..=j].iter_mut().enumerate() {
                *pr = a + (b - a) * i as f32 / (j - from) as f32;
            }
            (k, from) = (k + 1, j);
        }
    }
    let long = length(&line);
    let at = |pos, pressure| StrokeSample { pos, pressure };
    if long <= 0.0 || (start == 0.0 && end == 0.0) {
        return line.into_iter().zip(pressure).map(|(q, pr)| at(q, pr)).collect();
    }
    let eased = |gone: f32| {
        let u = gone / long;
        let up = if start > 0.0 { (u / start).min(1.0) } else { 1.0 };
        let down = if end > 0.0 { ((1.0 - u) / end).clamp(0.0, 1.0) } else { 1.0 };
        up * down
    };
    // where each taper stops, so that it is as long as asked however far apart the points are
    let mut knees = [start * long, (1.0 - end) * long];
    knees.sort_by(f32::total_cmp);
    let mut out = vec![at(line[0], pressure[0] * eased(0.0))];
    let mut gone = 0.0;
    for j in 1..line.len() {
        let step = line[j - 1].dist(line[j]);
        for knee in knees.iter().filter(|&&n| n > gone && n < gone + step) {
            let t = (knee - gone) / step;
            let pr = pressure[j - 1] + (pressure[j] - pressure[j - 1]) * t;
            out.push(at(line[j - 1].lerp(line[j], t), pr * eased(*knee)));
        }
        gone += step;
        out.push(at(line[j], pressure[j] * eased(gone)));
    }
    out
}

/// A stroke ready for the engine: the brush (turned over for a mirrored copy) and where it goes, from the corner.
struct Run {
    brush: BrushSettings,
    samples: Vec<StrokeSample>,
}

/// `run` mirrored left to right (`x`) and top to bottom (`y`) on a canvas of `w` by `h`.
fn flipped(run: &Run, x: bool, y: bool, (w, h): (f32, f32)) -> Run {
    let mut brush = run.brush.clone();
    let follows = brush.shape_dynamics && brush.angle_control == qsketch_core::brush::AngleControl::Direction;
    if x {
        brush.flip_x = !brush.flip_x;
        brush.angle = if follows { 180.0 - brush.angle } else { -brush.angle };
    }
    if y {
        brush.flip_y = !brush.flip_y;
        brush.angle = -brush.angle;
    }
    let over = |s: &StrokeSample| {
        let pos = Pt::new(if x { w - s.pos.x } else { s.pos.x }, if y { h - s.pos.y } else { s.pos.y });
        StrokeSample { pos, pressure: s.pressure }
    };
    Run { brush, samples: run.samples.iter().map(over).collect() }
}

/// Whether two runs go over the same places, one way or the other.
fn same(a: &Run, b: &Run) -> bool {
    a.samples.len() == b.samples.len()
        && (a.samples.iter().eq(&b.samples) || a.samples.iter().eq(b.samples.iter().rev()))
}

// ---- the tool

pub(super) fn stroke(s: &mut Session, a: &Args) -> Result<Reply> {
    let mode = a.word("mode", &MODES)?;
    let paint = mode == "paint";
    let color = match a.color(s, "color")? {
        Some(c) if !paint => bail!("{mode} takes no \"color\" (it was given {}): leave it out", c.to_hex()),
        Some(c) if c.a == 0 => bail!("see-through paint leaves no mark: \"mode\": \"erase\" rubs out"),
        Some(c) => c,
        None if paint => bail!("give the paint a \"color\""),
        None => Rgba8::BLACK,
    };
    let mode_said = mode;
    let mode = match mode {
        "erase" => PaintMode::Erase,
        "smudge" => PaintMode::Smudge,
        "blur" => PaintMode::Blur,
        _ => PaintMode::Paint,
    };
    let mut brush = brush(a)?;
    let paths = paths(a)?;
    let ends = taper(a)?;
    // a brush that pressure does nothing to, given pressure, gets thinner with less of it
    if (ends != [0.0; 2] || paths.iter().any(|p| p.pressed)) && !brush.pressure_size && !brush.pressure_opacity {
        brush.pressure_size = true;
    }
    let straight = a.on("straight")?;
    let seed = a.whole("seed", 0, u32::MAX)?.unwrap_or(1);
    let mirror = a.word("mirror", &MIRRORS)?;
    if paths.iter().map(|p| length(&p.points)).sum::<f32>() > LONGEST {
        bail!("these paths are more than {LONGEST} pixels long together: paint them in several calls, or nearer");
    }
    let (w, h) = (s.state().width, s.state().height);

    // every path and its mirrored copies, each with the seed it paints with
    let mut runs: Vec<(Run, u64)> = Vec::new();
    for (k, p) in paths.iter().enumerate() {
        let mut own = samples(p, straight, ends);
        for q in &mut own {
            q.pos = Pt::new(q.pos.x + 0.5, q.pos.y + 0.5);
            // (a hard brush lands on whole pixels: settled before mirroring, so that the copy is the mirror image)
            if !brush.antialias && brush.is_round() {
                q.pos = pixel_snap(q.pos, brush.dab_radius(q.pressure));
            }
        }
        let own = Run { brush: brush.clone(), samples: own };
        let size = (w as f32, h as f32);
        let mut copies = Vec::new();
        for (x, y) in [(true, false), (false, true), (true, true)] {
            if (!x || matches!(mirror, "x" | "both")) && (!y || matches!(mirror, "y" | "both")) {
                let copy = flipped(&own, x, y, size);
                if !same(&copy, &own) && !copies.iter().any(|c| same(c, &copy)) {
                    copies.push(copy);
                }
            }
        }
        let seed = (u64::from(seed) << 32) + k as u64 + 1;
        runs.extend(std::iter::once(own).chain(copies).map(|r| (r, seed)));
    }

    let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
    if mode == PaintMode::Erase {
        can_clear(s, &layers)?;
    }
    let tip = if brush.is_round() { None } else { library(&brush.tip, false) };
    let texture = if brush.texture_enabled { library(&brush.texture, true) } else { None };
    let mut reached = IRect::EMPTY;
    let mut changed = IRect::EMPTY;
    let done = s.each_cel(&layers, &frames, |d, i| {
        let before = d.layers[i].raster.clone();
        let selection = d.selection.clone();
        let mut dirty = IRect::EMPTY;
        for (run, seed) in &runs {
            let mut engine = StrokeEngine::new(run.brush.clone(), mode, color, &d.layers[i], selection.clone())
                .with_tip(tip.clone())
                .with_texture(texture.clone())
                .with_seed(*seed);
            let raster = &mut d.layers[i].raster;
            for q in &run.samples {
                engine.extend_deferred(raster, *q);
            }
            engine.finish(raster);
            dirty = join(dirty, engine.dirty_total());
        }
        reached = join(reached, dirty);
        let after = &d.layers[i].raster;
        for (x, y) in dirty.iter() {
            if before.get_pixel(x, y) != after.get_pixel(x, y) {
                changed = join(changed, IRect::new(x, y, 1, 1));
            }
        }
        Ok(())
    })?;
    if reached.is_empty() {
        bail!("the stroke falls outside the canvas, which is {w} x {h}");
    }
    if changed.is_empty() {
        s.notes.push("no pixel changed: the selection, locked transparency or an empty place kept it off".into());
    }
    let strokes = count(paths.len(), "stroke");
    let at = if changed.is_empty() { String::new() } else { format!(", changing {}", rect_said(changed)) };
    let did = match mode {
        PaintMode::Erase => "Erased",
        PaintMode::Smudge => "Smudged",
        PaintMode::Blur => "Blurred",
        _ => "Painted",
    };
    let text = format!(
        "{did} {strokes} with {}, {} px{at}{}.\n{}",
        brush.name,
        brush.size,
        cels_said(done, layers.len()),
        describe_all(s, &layers)
    );
    Ok(Reply::edit(format!("Stroke ({mode_said})"), text))
}

fn join(a: IRect, b: IRect) -> IRect {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b,
        (_, true) => a,
        _ => a.union(&b),
    }
}

// ---- draw_shape's soft edges

/// `draw_shape`'s schema: its `plain` arguments, with `smooth` and what that lets them be.
pub(super) fn draw_shape_schema(mut plain: Value) -> Value {
    let soft = "With \"smooth\", fractions are allowed.";
    plain["smooth"] = yes("Soft, anti-aliased edges, for painted art and textures: points, \"rect\", \"width\" and \"end_width\" may be fractions, edges cover pixels in part and blend with what is there. Default: whole pixels with hard edges, for pixel art.");
    for key in ["points", "rect", "width", "end_width"] {
        let p = &mut plain[key];
        p["description"] = json!(format!("{}. {soft}", p["description"].as_str().unwrap_or("").trim_end_matches('.')));
        match key {
            "points" => p["items"]["items"]["type"] = json!("number"),
            "rect" => p["items"]["type"] = json!("number"),
            _ => {
                p["type"] = json!("number");
                p["minimum"] = json!(0);
            }
        }
    }
    schema(plain, &["shape"])
}

/// An ellipse's outline as a polygon.
fn oval(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Pt> {
    let n = (rx.max(ry) * 4.0).ceil().clamp(32.0, 4096.0) as usize;
    (0..n)
        .map(|k| {
            let (sin, cos) = (k as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
            Pt::new(cx + rx * cos, cy + ry * sin)
        })
        .collect()
}

/// What a rect or an ellipse covers, `inward` pixels in from the edge of the box `[x, y, w, h]`.
fn boxed((w, h): (u32, u32), [x, y, bw, bh]: [f32; 4], round: bool, inward: f32) -> Mask {
    let mut c = Cover::new(w, h);
    let (bw2, bh2) = (bw / 2.0 - inward, bh / 2.0 - inward);
    if bw2 > 0.0 && bh2 > 0.0 {
        // (pixel x of the box spans x - 0.5 to x + 0.5)
        let (cx, cy) = (x - 0.5 + bw / 2.0, y - 0.5 + bh / 2.0);
        if round {
            c.polygon(&oval(cx, cy, bw2, bh2));
        } else {
            let at = |dx: f32, dy: f32| Pt::new(cx + dx * bw2, cy + dy * bh2);
            c.polygon(&[at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)]);
        }
    }
    c.finish()
}

/// A width that may be a fraction.
fn width_arg(a: &Args, key: &str) -> Result<Option<f32>> {
    match a.num(key)? {
        None => Ok(None),
        Some(n) if n > 0.0 && n <= 1024.0 => Ok(Some(n as f32)),
        Some(n) => bail!("{key:?} is a number above 0, up to 1024, not {n}"),
    }
}

/// Blends `color` over the pixels `mask` covers, by how much of each it covers, within the selection: a pixel half
/// covered goes half way from what it was to `color`, reckoned by what shows of each, so that a see-through pixel's
/// own color leaves no fringe.
fn lay(d: &mut DocState, layer: usize, mask: &Mask, color: Rgba8) {
    let selection = d.selection.clone();
    let l = &mut d.layers[layer];
    let locked = l.props.alpha_locked;
    let new = color.to_f32();
    for (x, y) in mask.bounds().intersect(&l.raster.rect()).iter() {
        let k = mask.coverage(x, y) * selection.as_ref().map_or(1.0, |m| m.coverage(x, y));
        if k <= 0.0 {
            continue;
        }
        let was = l.raster.get_pixel(x, y);
        let old = was.to_f32();
        let out = if locked {
            if was.a == 0 {
                continue;
            }
            let k = k * new[3];
            let c: [f32; 3] = std::array::from_fn(|i| old[i] + (new[i] - old[i]) * k);
            Rgba8::from_f32([c[0], c[1], c[2], old[3]])
        } else if k >= 1.0 {
            color
        } else {
            let alpha = old[3] + (new[3] - old[3]) * k;
            if alpha <= 0.0 {
                Rgba8::TRANSPARENT
            } else {
                let c: [f32; 3] = std::array::from_fn(|i| (old[i] * old[3] * (1.0 - k) + new[i] * new[3] * k) / alpha);
                Rgba8::from_f32([c[0], c[1], c[2], alpha])
            }
        };
        l.raster.set_pixel(x, y, out);
    }
    l.raster.prune_empty_tiles();
}

/// `draw_shape` with `smooth`: the kind and the colors have been looked at already.
pub(super) fn draw_smooth(
    s: &mut Session,
    a: &Args,
    kind: &str,
    fill: Option<Rgba8>,
    line: Option<Rgba8>,
) -> Result<Reply> {
    let size = (s.state().width, s.state().height);
    let (w, h) = size;
    let width = width_arg(a, "width")?.unwrap_or(1.0);
    let end = width_arg(a, "end_width")?.unwrap_or(width);
    let (inside, edge) = if matches!(kind, "rect" | "ellipse") {
        let bad = || anyhow!("a {kind} needs \"rect\", as [x, y, width, height], with a width and a height above 0");
        if a.get("points").is_some() {
            bail!("a {kind} is placed by \"rect\", not \"points\"");
        }
        let v = numbers(a.get("rect").ok_or_else(bad)?).ok_or_else(bad)?;
        let r: [f32; 4] = match v.as_slice() {
            &[x, y, bw, bh] if bw > 0.0 && bh > 0.0 && v.iter().all(|n| n.abs() <= FAR) => {
                [x as f32, y as f32, bw as f32, bh as f32]
            }
            _ => return Err(bad()),
        };
        if r[2].max(r[3]) > (4 * SIDE_MOST) as f32 {
            bail!("a {kind} of {} x {} is too large", r[2], r[3]);
        }
        let round = kind == "ellipse";
        let inside = boxed(size, r, round, 0.0);
        let ring = inside.subtract(&boxed(size, r, round, width));
        (inside, ring)
    } else {
        if a.get("rect").is_some() {
            bail!("a {kind} is placed by \"points\", not \"rect\"");
        }
        let mut points = soft_points_arg(a, "points")?;
        let least = if kind == "polygon" { 3 } else { 2 };
        if points.len() < least || (kind == "line" && points.len() > 2) {
            let many = if kind == "line" {
                "two points"
            } else if least == 3 {
                "three points or more"
            } else {
                "two points or more"
            };
            bail!("a {kind} takes {many}, not {}", points.len());
        }
        if length(&points) > LONGEST {
            bail!("a {kind} more than {LONGEST} pixels long is too long");
        }
        let mut inside = Cover::new(w, h);
        let mut edge = Cover::new(w, h);
        if kind == "polygon" {
            if fill.is_some() {
                inside.polygon(&points);
            }
            points.push(points[0]);
        }
        if line.is_some() {
            let path = if kind == "curve" { spline(&points) } else { points };
            edge.line(&path, width, end);
        }
        (inside.finish(), edge.finish())
    };
    let mirror = a.word("mirror", &MIRRORS)?;
    let mut masks = Vec::new();
    masks.extend(fill.map(|c| (c, mirrored(inside, mirror))));
    masks.extend(line.map(|c| (c, mirrored(edge, mirror))));
    if masks.iter().all(|(_, m)| m.is_empty()) {
        bail!("the {kind} falls outside the canvas, which is {w} x {h}");
    }
    let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
    if masks.iter().any(|(c, _)| c.a == 0) {
        can_clear(s, &layers)?;
    }
    let done = s.each_cel(&layers, &frames, |d, i| {
        masks.iter().for_each(|(c, m)| lay(d, i, m, *c));
        Ok(())
    })?;
    let at = masks.iter().fold(IRect::EMPTY, |r, (_, m)| join(r, m.bounds()));
    let text = format!(
        "Drew a smooth {kind}, {}{}.\n{}",
        rect_said(at),
        cels_said(done, layers.len()),
        describe_all(s, &layers)
    );
    Ok(Reply::edit(format!("Draw {kind}"), text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_brush_finds_its_tip_and_its_paper() {
        for b in BrushSettings::presets() {
            assert!(b.is_round() || library(&b.tip, false).is_some(), "{}: no tip {:?}", b.name, b.tip);
            assert!(!b.texture_enabled || library(&b.texture, true).is_some(), "{}: no {:?}", b.name, b.texture);
        }
    }
}
