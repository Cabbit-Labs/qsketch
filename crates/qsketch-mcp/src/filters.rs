//! The filters `apply_filter` offers: `qsketch-core`'s own, each with the settings it starts from and the limits the
//! app's sliders keep them in, and `pixel_outline`, a hard line for pixel art.

use anyhow::{anyhow, bail, Result};
use qsketch_core::filter::adjust::pixel_fn;
use qsketch_core::filter::{ColorBalance, Curves, DitherPattern, Levels, OffsetEdge, RadialMode};
use qsketch_core::{Filter, Mask, Raster, Rgba8};
use serde_json::{json, Map, Value};

use crate::session::{meant, Session};
use crate::tools::seamless::{self, Mend};

/// A setting's name, its least and its most.
type Limits = &'static [(&'static str, f64, f64)];

const TURN: (&str, f64, f64) = ("angle", -180.0, 180.0);
const CLOUDS: Limits = &[("scale", 4.0, 2048.0)];
const SEEDED_CELL: Limits = &[("cell", 3.0, 300.0)];

/// Every filter as it is with no settings given.
fn catalogue() -> Vec<(Filter, Limits)> {
    use Filter as F;
    let (black, white) = (Rgba8::BLACK, Rgba8::WHITE);
    vec![
        (
            F::HueSaturation { hue: 0.0, saturation: 0.0, lightness: 0.0, colorize: false },
            &[("hue", -360.0, 360.0), ("saturation", -100.0, 100.0), ("lightness", -100.0, 100.0)],
        ),
        (
            F::BrightnessContrast { brightness: 0.0, contrast: 0.0 },
            &[("brightness", -100.0, 100.0), ("contrast", -100.0, 100.0)],
        ),
        (F::Levels(Levels::default()), &[]),
        (F::Curves(Curves::default()), &[]),
        (F::ColorBalance(ColorBalance::default()), &[]),
        (F::Posterize { levels: 8 }, &[("levels", 2.0, 64.0)]),
        (F::GradientMap { colors: vec![black, white] }, &[]),
        (F::BlackWhite, &[]),
        (F::Palettize { colors: Vec::new(), pattern: DitherPattern::None, strength: 0.5 }, &[("strength", 0.0, 1.0)]),
        (F::ReplaceColor { from: black, to: white, tolerance: 0, soft: false }, &[("tolerance", 0.0, 255.0)]),
        (F::GaussianBlur { radius: 5.0 }, &[("radius", 0.1, 250.0)]),
        (F::BoxBlur { radius: 3 }, &[("radius", 1.0, 100.0)]),
        (F::MotionBlur { angle: 0.0, distance: 20.0 }, &[TURN, ("distance", 1.0, 256.0)]),
        (F::RadialBlur { amount: 20.0, mode: RadialMode::Spin }, &[("amount", 1.0, 100.0)]),
        (F::Ripple { amplitude: 6.0, wavelength: 24.0 }, &[("amplitude", -100.0, 100.0), ("wavelength", 2.0, 400.0)]),
        (
            F::Wave { wavelength: 60.0, amplitude: 10.0, angle: 0.0 },
            &[("wavelength", 2.0, 600.0), ("amplitude", 0.0, 200.0), TURN],
        ),
        (F::Twirl { angle: 90.0 }, &[("angle", -999.0, 999.0)]),
        (F::Spherize { amount: 50.0 }, &[("amount", -100.0, 100.0)]),
        (F::ZigZag { amount: 10.0, ridges: 5 }, &[("amount", -100.0, 100.0), ("ridges", 1.0, 20.0)]),
        (F::PolarCoordinates { to_polar: true }, &[]),
        (F::AddNoise { amount: 0.15, monochrome: false, gaussian: true, seed: 1 }, &[("amount", 0.0, 1.0)]),
        (F::Median { radius: 2 }, &[("radius", 1.0, 8.0)]),
        (F::DustAndScratches { radius: 2, threshold: 8 }, &[("radius", 1.0, 8.0), ("threshold", 0.0, 255.0)]),
        (F::Mosaic { cell: 8 }, &[("cell", 2.0, 200.0)]),
        (F::Crystallize { cell: 16, seed: 1 }, SEEDED_CELL),
        (F::Fragment, &[]),
        (F::ColorHalftone { radius: 6.0 }, &[("radius", 2.0, 64.0)]),
        (F::Pointillize { cell: 12, seed: 1, background: white }, SEEDED_CELL),
        (F::Clouds { scale: 128.0, seed: 1, color_a: black, color_b: white }, CLOUDS),
        (F::DifferenceClouds { scale: 128.0, seed: 1, color_a: black, color_b: white }, CLOUDS),
        (F::Sharpen, &[]),
        (F::SharpenMore, &[]),
        (
            F::UnsharpMask { amount: 1.0, radius: 2.0, threshold: 0 },
            &[("amount", 0.0, 5.0), ("radius", 0.1, 250.0), ("threshold", 0.0, 255.0)],
        ),
        (F::FindEdges, &[]),
        (F::Emboss { angle: 135.0, height: 3.0, amount: 1.0 }, &[TURN, ("height", 1.0, 20.0), ("amount", 0.1, 5.0)]),
        (F::Solarize, &[]),
        (F::Diffuse { distance: 3, seed: 1 }, &[("distance", 1.0, 50.0)]),
        (F::OilPaint { radius: 4, levels: 20 }, &[("radius", 1.0, 12.0), ("levels", 2.0, 64.0)]),
        (F::Wind { strength: 12, from_left: true, seed: 1 }, &[("strength", 1.0, 100.0)]),
        (F::HighPass { radius: 10.0 }, &[("radius", 0.1, 250.0)]),
        (F::Maximum { radius: 2 }, &[("radius", 1.0, 100.0)]),
        (F::Minimum { radius: 2 }, &[("radius", 1.0, 100.0)]),
        (F::Offset { dx: 0, dy: 0, edge: OffsetEdge::Wrap }, &[("dx", -16384.0, 16384.0), ("dy", -16384.0, 16384.0)]),
        (F::ChromaticAberration { amount: 4.0, radial: true, angle: 0.0 }, &[("amount", -50.0, 50.0), TURN]),
        (F::Dither { levels: 4, pattern: DitherPattern::Bayer4 }, &[("levels", 2.0, 32.0)]),
        (F::PixelSort { threshold: 0.5, vertical: false, reverse: false }, &[("threshold", 0.0, 1.0)]),
        (
            F::Scanlines { spacing: 4, darkness: 0.5, rgb_mask: false },
            &[("spacing", 2.0, 32.0), ("darkness", 0.0, 1.0)],
        ),
        (F::Vignette { amount: 0.7, softness: 0.6, color: black }, &[("amount", 0.0, 1.0), ("softness", 0.0, 1.0)]),
        (
            F::Glow { radius: 12.0, intensity: 1.0, threshold: 0.6 },
            &[("radius", 1.0, 250.0), ("intensity", 0.0, 4.0), ("threshold", 0.0, 0.99)],
        ),
        (F::Kaleidoscope { segments: 6, angle: 0.0 }, &[("segments", 2.0, 32.0), TURN]),
        (F::Outline { width: 4, color: black, inside: false }, &[("width", 1.0, 64.0)]),
        (F::Glitch { amount: 24.0, seed: 1 }, &[("amount", 1.0, 200.0)]),
        (F::PencilSketch { radius: 6.0, strength: 1.0 }, &[("radius", 0.5, 100.0), ("strength", 0.2, 4.0)]),
    ]
}

/// A filter ready to run.
pub enum Chosen {
    Core(Filter),
    PixelOutline { color: Rgba8, corners: bool, inside: bool, selective: bool },
    MendSeam(Mend),
}

pub const PIXEL_OUTLINE: &str = "pixel_outline";

pub fn ids() -> Vec<&'static str> {
    [PIXEL_OUTLINE, seamless::MEND_SEAM].into_iter().chain(catalogue().iter().map(|(f, _)| f.id())).collect()
}

/// A filter's settings as JSON: what is inside `{"GaussianBlur": {...}}`; null for one that has none.
fn settings_of(f: &Filter) -> Result<(String, Value)> {
    Ok(match serde_json::to_value(f)? {
        Value::Object(m) => m.into_iter().next().ok_or_else(|| anyhow!("a filter with no name"))?,
        name => (name.as_str().unwrap_or_default().to_string(), Value::Null),
    })
}

fn is_color(v: &Value) -> bool {
    v.as_object().is_some_and(|m| m.len() == 4 && ["r", "g", "b", "a"].iter().all(|k| m.contains_key(*k)))
}

/// `given` made what a setting that is `now` has to be.
fn fitted(s: &mut Session, key: &str, now: &Value, given: &Value, limits: Limits) -> Result<Value> {
    if is_color(now) {
        return Ok(serde_json::to_value(s.color(given)?)?);
    }
    match (now, given) {
        (Value::Object(now), Value::Object(given)) => merged(s, now, given, limits).map(Value::Object),
        (Value::Number(n), Value::Number(g)) => {
            let v = g.as_f64().unwrap_or(0.0);
            if let Some((_, lo, hi)) = limits.iter().find(|l| l.0 == key).filter(|l| v < l.1 || v > l.2) {
                bail!("{key:?} is a number from {lo} to {hi}, not {v}");
            }
            if n.is_f64() {
                return Ok(json!(v));
            }
            if v.fract() != 0.0 || v.abs() > u32::MAX as f64 {
                bail!("{key:?} is a whole number, not {v}");
            }
            Ok(json!(v as i64))
        }
        // (the variants' names are capitalized: "wrap" is Wrap)
        (Value::String(_), Value::String(g)) => {
            let mut c = g.chars();
            Ok(json!(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()))
        }
        (Value::Bool(_), Value::Bool(_)) => Ok(given.clone()),
        (Value::Array(_), Value::Array(list)) if key == "colors" => {
            let colors = list.iter().map(|c| s.color(c)).collect::<Result<Vec<_>>>()?;
            if colors.is_empty() || colors.len() > qsketch_core::palette::MAX_COLORS {
                bail!("\"colors\" is a list of 1 to {} colors", qsketch_core::palette::MAX_COLORS);
            }
            Ok(serde_json::to_value(colors)?)
        }
        (Value::Array(_), Value::Array(_)) => Ok(given.clone()),
        _ => bail!("{key:?} is like {}, not {given}", said(now)),
    }
}

fn merged(
    s: &mut Session,
    now: &Map<String, Value>,
    given: &Map<String, Value>,
    limits: Limits,
) -> Result<Map<String, Value>> {
    let mut out = now.clone();
    for (key, v) in given {
        let Some(old) = now.get(key) else {
            let known: Vec<&str> = now.keys().map(String::as_str).collect();
            bail!("there is no setting {key:?}{}", meant(key, &known));
        };
        out.insert(key.clone(), fitted(s, key, old, v, limits)?);
    }
    Ok(out)
}

/// Filter `id` with `settings` in place of the ones it starts from.
pub fn choose(s: &mut Session, id: &str, settings: &Map<String, Value>) -> Result<Chosen> {
    if id == PIXEL_OUTLINE {
        let now = json!({"color": Rgba8::BLACK, "corners": false, "inside": false, "selective": false});
        let now = now.as_object().cloned().unwrap_or_default();
        let set = merged(s, &now, settings, &[])?;
        let on = |k: &str| set[k].as_bool().unwrap_or(false);
        let selective = on("selective");
        if selective && settings.contains_key("color") {
            bail!("a selective outline makes its colors from what it goes round: leave out \"color\"");
        }
        let color = serde_json::from_value(set["color"].clone())?;
        return Ok(Chosen::PixelOutline { color, corners: on("corners"), inside: on("inside"), selective });
    }
    if id == seamless::MEND_SEAM {
        return Ok(Chosen::MendSeam(seamless::choose_mend(s, settings)?));
    }
    let Some((mut start, limits)) = catalogue().into_iter().find(|(f, _)| f.id() == id) else {
        bail!("no filter is called {id:?}{}", meant(id, &ids()));
    };
    if let Filter::Palettize { colors, .. } = &mut start {
        *colors = s.state().palette.colors.clone();
        if colors.is_empty() && !settings.contains_key("colors") {
            bail!("palettize snaps to the document's palette, and it has none: set_palette gives it one, or pass \"colors\"");
        }
    }
    if id == "replace_color" && !(settings.contains_key("from") && settings.contains_key("to")) {
        bail!("replace_color needs \"from\" and \"to\", each a color");
    }
    let (name, now) = settings_of(&start)?;
    let Value::Object(now) = now else {
        if let Some(key) = settings.keys().next() {
            bail!("{id} has no settings, so none called {key:?}");
        }
        return Ok(Chosen::Core(start));
    };
    let set = merged(s, &now, settings, limits)?;
    let filter = serde_json::from_value(json!({ name: set })).map_err(|e| anyhow!("{id}'s settings: {e}"))?;
    Ok(Chosen::Core(filter))
}

/// The filters an adjustment layer can hold: those that change each pixel by its own color alone.
pub fn adjustment_ids() -> Vec<&'static str> {
    catalogue().iter().filter(|(f, _)| pixel_fn(f).is_some()).map(|(f, _)| f.id()).collect()
}

/// `now` with `settings` in place of its own.
pub fn changed(s: &mut Session, now: &Filter, settings: &Map<String, Value>) -> Result<Filter> {
    let limits = catalogue().into_iter().find(|(f, _)| f.id() == now.id()).map_or(&[][..], |(_, l)| l);
    let (name, values) = settings_of(now)?;
    let Value::Object(values) = values else {
        if let Some(key) = settings.keys().next() {
            bail!("{} has no settings, so none called {key:?}", now.id());
        }
        return Ok(now.clone());
    };
    let set = merged(s, &values, settings, limits)?;
    serde_json::from_value(json!({ name: set })).map_err(|e| anyhow!("{}'s settings: {e}", now.id()))
}

/// A filter and those of its settings that are not as it starts: "hue_saturation (hue 40)".
pub fn summed_up(f: &Filter) -> String {
    let start = catalogue().into_iter().find(|(start, _)| start.id() == f.id()).and_then(|(f, _)| settings_of(&f).ok());
    let (Some((_, Value::Object(start))), Ok((_, Value::Object(now)))) = (start, settings_of(f)) else {
        return f.id().to_string();
    };
    let own: Vec<String> =
        now.iter().filter(|(k, v)| start.get(*k) != Some(*v)).map(|(k, v)| format!("{k} {}", said(v))).collect();
    if own.is_empty() {
        f.id().to_string()
    } else {
        format!("{} ({})", f.id(), own.join(", "))
    }
}

/// The pixels a one-pixel line round what `r` shows lies on: just outside it, or its own outermost ones.
pub fn outline_mask(r: &Raster, corners: bool, inside: bool) -> Mask {
    let solid = |x: i32, y: i32| r.get_pixel(x, y).a >= 128;
    let sides: &[(i32, i32)] = &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
    let sides = if corners { sides } else { &sides[..4] };
    let mut m = Mask::new(r.width(), r.height());
    let Some(near) = r.bounds().map(|b| b.expand(1).intersect(&r.rect())) else { return m };
    for (x, y) in near.iter() {
        // (inside, the canvas's edge counts as the picture's)
        if solid(x, y) == inside && sides.iter().any(|(dx, dy)| solid(x + dx, y + dy) != inside) {
            m.set(x, y, 255);
        }
    }
    m.recompute_bounds();
    m
}

/// A setting's value as a person writes it.
fn said(v: &Value) -> String {
    match v {
        v if is_color(v) => serde_json::from_value::<Rgba8>(v.clone()).map(|c| c.to_hex()).unwrap_or_default(),
        Value::Array(list) if list.iter().any(is_color) => {
            format!("[{}]", list.iter().map(said).collect::<Vec<_>>().join(", "))
        }
        Value::Object(m) => {
            format!("{{{}}}", m.iter().map(|(k, v)| format!("{k}: {}", said(v))).collect::<Vec<_>>().join(", "))
        }
        // (an f32's 0.15 is 0.15000000596 as JSON's f64)
        Value::Number(n) if n.is_f64() => format!("{}", n.as_f64().unwrap_or(0.0) as f32),
        other => other.to_string(),
    }
}

/// Every filter, what it does, and its settings with where they start and their limits: the guide's topic "filters".
pub fn guide() -> String {
    let mut out = String::from(
        "## Filters\n\n`apply_filter` with `filter` one of these and `settings` any of its settings (the value shown is where it starts).\n\n\
         - **pixel_outline**: a hard line one pixel wide round what the layer shows, for pixel art. color #000000, corners false (true: fills the diagonal steps too), inside false (true: recolors the outermost pixels), selective false (true: each pixel a darker shade of what it borders, the palette's nearest when it has one, in place of one color).\n",
    );
    out += seamless::MEND_GUIDE;
    for (f, limits) in catalogue() {
        let settings = match settings_of(&f) {
            Ok((_, Value::Object(m))) if f.id() == "palettize" => {
                format!("colors (the document's palette), pattern {} (none, bayer2, bayer4, bayer8, noise), strength 0.5 (0 to 1)", m["pattern"])
            }
            Ok((_, Value::Object(m))) => {
                let one = |(k, v): (&String, &Value)| {
                    let limit = limits.iter().find(|l| l.0 == k).map(|l| format!(" ({} to {})", l.1, l.2));
                    format!("{k} {}{}", said(v), limit.unwrap_or_default())
                };
                m.iter().map(one).collect::<Vec<_>>().join(", ")
            }
            _ => "no settings".into(),
        };
        out += &format!("- **{}**: {} {settings}.\n", f.id(), f.describe());
    }
    out + "\nWords: mode spin or zoom; edge wrap, transparent or repeat; pattern none, bayer2, bayer4, bayer8 or noise."
}
