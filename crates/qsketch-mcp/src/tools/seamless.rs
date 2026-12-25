//! Seamless textures: filters that read on past each edge of the canvas with the opposite side, so that a picture that
//! tiles still tiles when they are done.

use qsketch_core::Filter as F;

use super::*;

/// How far (pixels) what `chosen` makes of a pixel can depend on the others: how much of the picture's other side a
/// wrapped run needs round it. Refuses a filter that wrapping means nothing to, saying why.
pub(super) fn reach(id: &str, chosen: &Chosen) -> Result<i32> {
    let f = match chosen {
        Chosen::PixelOutline { .. } => return Ok(1),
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
