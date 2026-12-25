//! Seamless textures: filters that read on past each edge of the canvas with the opposite side, so that a picture that
//! tiles still tiles when they are done, and `mend_seam`, which makes the opposite sides of one meet.

use qsketch_core::Filter as F;

use super::*;

/// How far (pixels) what `chosen` makes of a pixel can depend on the others: how much of the picture's other side a
/// wrapped run needs round it. Refuses a filter that wrapping means nothing to, saying why.
pub(super) fn reach(id: &str, chosen: &Chosen) -> Result<i32> {
    let f = match chosen {
        Chosen::PixelOutline { .. } => return Ok(1),
        Chosen::MendSeam(_) => bail!("{MEND_SEAM} works on the two sides of the seam itself: leave out \"wrap\""),
        Chosen::Core(f) => f,
    };
    let why = match f {
        F::ChromaticAberration { radial: true, .. } => {
            "spreads out from the canvas's middle when \"radial\" is true: set \"radial\": false to wrap it"
        }
        F::GaussianBlur { .. }
        | F::BoxBlur { .. }
        | F::MotionBlur { .. }
        | F::Median { .. }
        | F::DustAndScratches { .. }
        | F::Maximum { .. }
        | F::Minimum { .. }
        | F::Sharpen
        | F::SharpenMore
        | F::UnsharpMask { .. }
        | F::HighPass { .. }
        | F::FindEdges
        | F::Emboss { .. }
        | F::Diffuse { .. }
        | F::OilPaint { .. }
        | F::Wind { .. }
        | F::Fragment
        | F::Glow { .. }
        | F::PencilSketch { .. }
        | F::Outline { .. }
        // (one past what core says, for the samples that fall between pixels and a gust's last one)
        | F::ChromaticAberration { .. } => return Ok(f.margin() + 1),
        F::Offset { .. } => "goes round the edges by itself, with \"edge\": \"wrap\"",
        F::HueSaturation { .. }
        | F::BrightnessContrast { .. }
        | F::Levels(_)
        | F::Curves(_)
        | F::ColorBalance(_)
        | F::Posterize { .. }
        | F::GradientMap { .. }
        | F::BlackWhite
        | F::Palettize { .. }
        | F::ReplaceColor { .. }
        | F::Solarize
        | F::AddNoise { .. }
        | F::Dither { .. } => "changes each pixel without looking at its neighbors, so it makes no seam",
        F::RadialBlur { .. }
        | F::Twirl { .. }
        | F::Spherize { .. }
        | F::ZigZag { .. }
        | F::PolarCoordinates { .. }
        | F::Kaleidoscope { .. }
        | F::Vignette { .. } => "works round the canvas's middle, so its opposite sides would not meet either way",
        _ => "lays a pattern of its own from the canvas's corner, which reading round the edges would not make meet",
    };
    bail!("\"wrap\" is for filters that mix a pixel with its neighbors (blurs, sharpening, median, emboss...): {id} {why}; leave out \"wrap\"")
}

/// Runs `f` on the picture of layer `i` set amid copies of itself, `pad` pixels of them all round, and keeps what `f`
/// made of the middle. The selection keeps its place on the middle (with none, the middle is what is selected): it says
/// which pixels change, and what they are mixed with comes from all round, selected or not.
pub(super) fn wrapped<T>(d: &mut DocState, i: usize, pad: i32, f: impl FnOnce(&mut DocState) -> T) -> T {
    let (w, h) = (d.width as i32, d.height as i32);
    let (big_w, big_h) = (w + 2 * pad, h + 2 * pad);
    let plain = d.layers[i].raster.to_rgba();
    let mut around = Vec::with_capacity((big_w * big_h) as usize * 4);
    for y in 0..big_h {
        let row = &plain[((y - pad).rem_euclid(h) * w) as usize * 4..][..w as usize * 4];
        for x in 0..big_w {
            around.extend_from_slice(&row[(x - pad).rem_euclid(w) as usize * 4..][..4]);
        }
    }
    let mut big = DocState::new(big_w as u32, big_h as u32, None);
    big.palette = d.palette.clone();
    big.layers[0].props.alpha_locked = d.layers[i].props.alpha_locked;
    big.layers[0].raster = Raster::from_rgba(big_w as u32, big_h as u32, &around);
    let middle = IRect::new(pad, pad, w, h);
    big.selection = Some(match &d.selection {
        Some(m) => Arc::new(m.with_canvas_size(big_w as u32, big_h as u32, pad, pad)),
        None => Arc::new(Mask::from_rect(big_w as u32, big_h as u32, middle)),
    });
    let out = f(&mut big);
    let to = &mut d.layers[i].raster;
    for (x, y) in middle.iter() {
        let c = big.layers[0].raster.get_pixel(x, y);
        if c != to.get_pixel(x - pad, y - pad) {
            to.set_pixel(x - pad, y - pad, c);
        }
    }
    to.prune_empty_tiles();
    out
}

// ---- mending a seam

pub(crate) const MEND_SEAM: &str = "mend_seam";

pub(crate) const MEND_GUIDE: &str = "- **mend_seam**: makes opposite sides of the canvas, or of the selection's box, meet: within \"width\" of each, the picture fades into the mirror image of the other side, half and half at the very edge, so that the two edge pixels come out alike. A see-through pixel is left alone and nothing of it is mixed into its mirror. direction both (across: the left and right sides meet; down: the top and bottom; both), width 32 (1 to 4096; at most half the box is used).\n";

/// What `mend_seam` is asked to do.
pub(crate) struct Mend {
    across: bool,
    down: bool,
    wide: i32,
    /// The selection's box, or the canvas.
    area: IRect,
}

pub(crate) fn choose_mend(s: &mut Session, settings: &serde_json::Map<String, Value>) -> Result<Mend> {
    let known = ["direction", "width"];
    if let Some(k) = settings.keys().find(|k| !known.contains(&k.as_str())) {
        bail!("there is no setting {k:?}{}", crate::session::meant(k, &known));
    }
    let a = Args { map: settings, tool: MEND_SEAM };
    let direction = a.word("direction", &["both", "across", "down"])?;
    let asked = a.whole("width", 1, 4096)?;
    let d = s.state();
    let area = d.selection.as_ref().map_or(d.rect(), |m| m.bounds().intersect(&d.rect()));
    let (across, down) = (direction != "down", direction != "across");
    let mut wide = asked.unwrap_or(32) as i32;
    for (on, side, way) in [(across, area.w, "across"), (down, area.h, "down")] {
        if on && side < 2 {
            let what = if d.selection.is_some() { "the selection" } else { "the canvas" };
            bail!("{MEND_SEAM} {way} needs at least 2 pixels that way, and {what} is {side}: change \"direction\"");
        }
        if on {
            wide = wide.min(side / 2);
        }
    }
    if asked.is_some_and(|w| w as i32 > wide) {
        s.notes.push(format!("\"width\" is at most half the side it works along, so it was {wide}"));
    }
    Ok(Mend { across, down, wide, area })
}

/// Fades each side of the area into the other's mirror image: across first, then down, which keeps the sides alike.
pub(super) fn mend(d: &mut DocState, i: usize, m: &Mend) {
    let selection = d.selection.clone();
    let layer = &mut d.layers[i];
    let locked = layer.props.alpha_locked;
    let r = &mut layer.raster;
    let b = m.area;
    // (the lines along which pixels mirror each other: how many, how long, and where the `k`th of line `n` is)
    for (on, lines, long, down) in [(m.across, b.h, b.w, false), (m.down, b.w, b.h, true)] {
        if !on {
            continue;
        }
        let at = |n: i32, k: i32| if down { (b.x + n, b.y + k) } else { (b.x + k, b.y + n) };
        for n in 0..lines {
            for k in 0..m.wide {
                let (one, two) = (at(n, k), at(n, long - 1 - k));
                let (p, q) = (r.get_pixel(one.0, one.1), r.get_pixel(two.0, two.1));
                if p.a == 0 || q.a == 0 {
                    continue;
                }
                let t = 1.0 - k as f32 / m.wide as f32;
                let share = 0.5 * t * t * (3.0 - 2.0 * t);
                for ((x, y), own, other) in [(one, p, q), (two, q, p)] {
                    let cover = selection.as_ref().map_or(1.0, |s| s.coverage(x, y));
                    if cover > 0.0 {
                        let mut new = mixed(own, other, share * cover);
                        if locked {
                            new.a = own.a;
                        }
                        r.set_pixel(x, y, new);
                    }
                }
            }
        }
    }
}

/// `a` with `t` of `b` in place of it, each color counting for as much as it is there.
fn mixed(a: Rgba8, b: Rgba8, t: f32) -> Rgba8 {
    let (p, q) = (a.a as f32 * (1.0 - t), b.a as f32 * t);
    let alpha = p + q;
    let part = |x: u8, y: u8| ((x as f32 * p + y as f32 * q) / alpha).round() as u8;
    Rgba8::new(part(a.r, b.r), part(a.g, b.g), part(a.b, b.b), alpha.round() as u8)
}
