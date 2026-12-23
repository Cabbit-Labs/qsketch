//! The tools that know about pixel art: shading a flat shape by its form, patterns, stamping a piece again and again,
//! text in a pixel font, and a check for what tends to go wrong. All of it is whole pixels in exactly the colors given.

use qsketch_core::palette::{from_oklab, oklab};

use super::*;

// ---- setting pixels

/// Pixels by place.
type Dots = Vec<((i32, i32), Rgba8)>;

/// Sets pixels of the picture shown on `layer` to colors, within the selection (its half covered pixels and more) and
/// only where there are pixels already when the layer's transparency is locked. A see-through color clears. Answers how
/// many it set.
fn set_pixels(d: &mut DocState, layer: usize, pixels: impl IntoIterator<Item = ((i32, i32), Rgba8)>) -> usize {
    let (canvas, selection) = (d.rect(), d.selection.clone());
    let l = &mut d.layers[layer];
    let locked = l.props.alpha_locked;
    let mut n = 0;
    for ((x, y), c) in pixels {
        if !canvas.contains(x, y) || selection.as_ref().is_some_and(|m| m.get(x, y) < 128) {
            continue;
        }
        let c = match l.raster.get_pixel(x, y).a {
            0 if locked => continue,
            a if locked => c.with_alpha(a),
            _ => c,
        };
        l.raster.set_pixel(x, y, c);
        n += 1;
    }
    l.raster.prune_empty_tiles();
    n
}

/// How the colors of a ramp meet.
pub(super) const STYLES: [&str; 4] = ["hard", "bayer2", "bayer4", "bayer8"];

/// Which of `n` colors a pixel gets, `t` (0 to 1) of the way along them: in bands, or mixed by an ordered dither.
pub(super) fn band(t: f32, n: usize, style: &str, x: i32, y: i32) -> usize {
    let t = t.clamp(0.0, 1.0);
    let i = match style {
        "bayer2" => t * (n - 1) as f32 + bayer(1, x, y),
        "bayer4" => t * (n - 1) as f32 + bayer(2, x, y),
        "bayer8" => t * (n - 1) as f32 + bayer(3, x, y),
        _ => t * n as f32,
    };
    (i as usize).min(n - 1)
}

/// The threshold (over 0 and under 1) of the ordered dither whose tile is 2 to the `order` across.
fn bayer(order: u32, x: i32, y: i32) -> f32 {
    let mut v = 0;
    for bit in 0..order {
        let (bx, by) = (x >> bit & 1, y >> bit & 1);
        v = v * 4 + ((bx ^ by) << 1 | by);
    }
    (v as f32 + 0.5) / (1 << (2 * order)) as f32
}

/// A number for a place, from 0 to 1, the same every time for the same `seed`.
fn chance(seed: u32, x: i32, y: i32) -> f32 {
    let mut v = (seed as u64) << 40 ^ (x as u32 as u64) << 20 ^ y as u32 as u64;
    for k in [0xbf58_476d_1ce4_e5b9_u64, 0x94d0_49bb_1331_11eb] {
        v = (v ^ v >> 30).wrapping_add(0x9e37_79b9_7f4a_7c15).wrapping_mul(k);
    }
    ((v ^ v >> 31) >> 40) as f32 / (1u32 << 24) as f32
}

fn colors_arg(s: &mut Session, a: &Args, least: usize, most: usize) -> Result<Option<Vec<Rgba8>>> {
    let Some(v) = a.get("colors") else { return Ok(None) };
    let list = v.as_array().ok_or_else(|| anyhow!("\"colors\" is a list of colors"))?;
    if !(least..=most).contains(&list.len()) {
        bail!("{} takes {least} to {most} \"colors\", not {}", a.tool, list.len());
    }
    list.iter().map(|c| s.color(c)).collect::<Result<_>>().map(Some)
}

// ---- patterns (fill's "pattern")

const PATTERNS: [&str; 6] = ["checker", "stripes", "bricks", "dither", "noise", "scatter"];

/// A pattern over the canvas, from its top left corner: the color of each pixel it covers.
pub(super) fn pattern(s: &mut Session, v: &Value) -> Result<(&'static str, Dots)> {
    let map = v
        .as_object()
        .ok_or_else(|| anyhow!("\"pattern\" is {{\"kind\": one of {}, \"colors\": [...]}}", PATTERNS.join(", ")))?;
    let known = ["kind", "colors", "size", "direction", "amount", "seed"];
    if let Some(k) = map.keys().find(|k| !known.contains(&k.as_str())) {
        bail!("a pattern has no {k:?}{}", crate::session::meant(k, &known));
    }
    let a = &Args { map, tool: "a pattern" };
    a.need("kind")?;
    a.need("colors")?;
    let kind = a.word("kind", &PATTERNS)?;
    let (least, most) = match kind {
        "checker" | "dither" => (1, 2),
        "bricks" => (2, 3),
        _ => (1, 8),
    };
    let colors = colors_arg(s, &Args { map, tool: kind }, least, most)?.unwrap_or_default();
    let usual = match kind {
        "bricks" => [8, 4],
        "noise" => [8, 8],
        _ => [1, 1],
    };
    let [sw, sh] = match a.get("size") {
        None => usual,
        Some(Value::Number(_)) => [a.whole("size", 1, 1024)?.unwrap_or(1) as i32; 2],
        Some(_) => a.wholes::<2>("size", "a number or [width, height]")?.unwrap_or(usual),
    };
    if sw < 1 || sh < 1 || (kind == "bricks" && (sw < 2 || sh < 2)) {
        bail!("{sw} x {sh} is too small a \"size\" for {kind}");
    }
    let amount = a.num("amount")?.unwrap_or(if kind == "scatter" { 0.1 } else { 0.5 }) as f32;
    if !(0.0..=1.0).contains(&amount) {
        bail!("\"amount\" is a share from 0 to 1, not {amount}");
    }
    let seed = a.whole("seed", 0, u32::MAX)?.unwrap_or(1);
    let direction = a.word("direction", &["horizontal", "vertical", "diagonal", "antidiagonal"])?;
    let (w, h) = (s.state().width as i32, s.state().height as i32);
    let n = colors.len() as i32;
    let all = s.state().rect();
    // (a second color left out leaves those pixels as they are)
    let nth = |i: i32| colors.get(i as usize).copied();
    let color: Box<dyn Fn(i32, i32) -> Option<Rgba8>> = match kind {
        "checker" => Box::new(|x, y| nth((x / sw + y / sh) % 2)),
        "stripes" => {
            let of = n.max(2);
            Box::new(move |x, y| {
                nth(match direction {
                    "horizontal" => y / sh % of,
                    "vertical" => x / sw % of,
                    "diagonal" => (x + y) / sw % of,
                    _ => (x - y).div_euclid(sw).rem_euclid(of),
                })
            })
        }
        "bricks" => Box::new(|x, y| {
            let along = (x + if y / sh % 2 == 1 { sw / 2 } else { 0 }) % sw;
            let mortar = along == sw - 1 || y % sh == sh - 1;
            if mortar {
                nth(1)
            } else if y % sh == 0 && n == 3 {
                nth(2)
            } else {
                nth(0)
            }
        }),
        "dither" => Box::new(|x, y| nth(i32::from(bayer(2, x, y) >= amount))),
        "noise" => {
            let field = clouds(w, h, sw, sh, seed);
            Box::new(move |x, y| {
                let t = field[(y * w + x) as usize];
                if n == 1 {
                    nth(0).filter(|_| t < amount)
                } else {
                    nth(((t * n as f32) as i32).min(n - 1))
                }
            })
        }
        _ => {
            // single pixels, none touching another, across the canvas's edges too
            let mut taken = vec![false; (w * h) as usize];
            for (x, y) in all.iter().filter(|&(x, y)| chance(seed, x, y) < amount) {
                let near = |dx: i32, dy: i32| taken[((y + dy).rem_euclid(h) * w + (x + dx).rem_euclid(w)) as usize];
                if !(-1..=1).any(|dy| (-1..=1).any(|dx| near(dx, dy))) {
                    taken[(y * w + x) as usize] = true;
                }
            }
            Box::new(move |x, y| {
                nth((chance(seed ^ 0x5bd1, x, y) * n as f32) as i32).filter(|_| taken[(y * w + x) as usize])
            })
        }
    };
    Ok((kind, all.iter().filter_map(|(x, y)| color(x, y).map(|c| ((x, y), c))).collect()))
}

/// Smooth noise that meets itself at the canvas's edges, its lumps about `sw` by `sh`: each pixel's rank among all of
/// them, from 0 to 1, so that a share of the values is that share of the pixels.
fn clouds(w: i32, h: i32, sw: i32, sh: i32, seed: u32) -> Vec<f32> {
    let layer = |sw: i32, sh: i32, seed: u32| {
        let (nx, ny) = ((w / sw).max(1), (h / sh).max(1));
        move |x: i32, y: i32| {
            let (u, v) = ((x as f32 + 0.5) * nx as f32 / w as f32, (y as f32 + 0.5) * ny as f32 / h as f32);
            let (i, j) = (u as i32, v as i32);
            let ease = |t: f32| t * t * (3.0 - 2.0 * t);
            let (fx, fy) = (ease(u.fract()), ease(v.fract()));
            let at = |i: i32, j: i32| chance(seed, i % nx, j % ny);
            let row = |j: i32| at(i, j) + (at(i + 1, j) - at(i, j)) * fx;
            row(j) + (row(j + 1) - row(j)) * fy
        }
    };
    let (large, small) = (layer(sw, sh, seed), layer((sw / 2).max(1), (sh / 2).max(1), seed ^ 0x9e37));
    let values: Vec<f32> =
        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| large(x, y) + 0.4 * small(x, y)).collect();
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut rank = vec![0.0; values.len()];
    order.iter().enumerate().for_each(|(k, &i)| rank[i] = k as f32 / values.len() as f32);
    rank
}

pub(super) fn fill_pattern(s: &mut Session, a: &Args, layers: &[usize], frames: &[usize]) -> Result<Reply> {
    let (kind, pixels) = pattern(s, a.need("pattern")?)?;
    if pixels.iter().any(|(_, c)| c.a == 0) {
        can_clear(s, layers)?;
    }
    let mut set = 0;
    let done = s.each_cel(layers, frames, |d, i| {
        set += set_pixels(d, i, pixels.iter().copied());
        Ok(())
    })?;
    let (set, on) = (count(set, "pixel"), cels_said(done, layers.len()));
    Ok(Reply::edit("Pattern", format!("Filled {set} with {kind}{on}.\n{}", describe_all(s, layers))))
}

type Ends = ([i32; 2], [i32; 2]);

/// A gradient in nothing but the colors given: in bands, or dithered.
pub(super) fn fill_banded(
    s: &mut Session,
    layers: &[usize],
    frames: &[usize],
    (from, to): Ends,
    stops: &[Rgba8],
    radial: bool,
    style: &str,
) -> Result<Reply> {
    let (dx, dy) = ((to[0] - from[0]) as f32, (to[1] - from[1]) as f32);
    let long = f32::hypot(dx, dy);
    if long == 0.0 {
        bail!("a gradient goes \"from\" one pixel \"to\" another, and these are the same");
    }
    if stops.iter().any(|c| c.a == 0) {
        can_clear(s, layers)?;
    }
    let along = |x: i32, y: i32| {
        let (x, y) = ((x - from[0]) as f32, (y - from[1]) as f32);
        if radial {
            f32::hypot(x, y) / long
        } else {
            (x * dx + y * dy) / (long * long)
        }
    };
    let all = s.state().rect();
    let done = s.each_cel(layers, frames, |d, i| {
        set_pixels(d, i, all.iter().map(|(x, y)| ((x, y), stops[band(along(x, y), stops.len(), style, x, y)])));
        Ok(())
    })?;
    let (n, on) = (count(stops.len(), "color"), cels_said(done, layers.len()));
    Ok(Reply::edit("Gradient", format!("Filled with a gradient of {n}{on}.\n{}", describe_all(s, layers))))
}

// ---- outlines (apply_filter's pixel_outline)

/// Colors the outline `m` a darker shade of what each of its pixels borders on (or of itself, inside): the nearest of
/// the palette's darker colors when it has one, `plain` where there is nothing.
pub(super) fn outline_softly(d: &mut DocState, layer: usize, m: &Mask, plain: Rgba8) {
    let r = d.layers[layer].raster.clone();
    let mut known: HashMap<Rgba8, Rgba8> = HashMap::new();
    let mut darker = |c: Rgba8| {
        *known.entry(c).or_insert_with(|| {
            let [l, a, b] = oklab(c);
            let want = [l * 0.6, a, b - 0.01];
            let far = |p: &Rgba8| oklab(*p).iter().zip(want).map(|(p, q)| (p - q) * (p - q)).sum::<f32>();
            let below = d.palette.colors.iter().filter(|p| p.a == 255 && oklab(**p)[0] < l - 0.05);
            below.min_by(|p, q| far(p).total_cmp(&far(q))).copied().unwrap_or_else(|| from_oklab(want))
        })
    };
    let pixels: Dots = m
        .bounds()
        .iter()
        .filter(|&(x, y)| m.get(x, y) >= 128)
        .map(|(x, y)| {
            let own = r.get_pixel(x, y);
            let near = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy)));
            let beside = |&(i, j): &(i32, i32)| r.get_pixel(i, j).a >= 128;
            // (by its sides first, then its corners; the darkest of them)
            let sides = SIDES.iter().map(|(dx, dy)| (x + dx, y + dy)).filter(beside).collect::<Vec<_>>();
            let from = if sides.is_empty() { near.filter(beside).collect() } else { sides };
            let dark = |c: &Rgba8| oklab(*c)[0];
            let next = from.into_iter().map(|(i, j)| r.get_pixel(i, j)).min_by(|p, q| dark(p).total_cmp(&dark(q)));
            let c = if own.a >= 128 { Some(own) } else { next };
            ((x, y), c.map_or(plain, |c| darker(c.with_alpha(255))))
        })
        .collect();
    set_pixels(d, layer, pixels);
}

// ---- ways of looking (render's "look" and "onion")

/// Makes a picture its silhouette, or its lightness alone.
pub(super) fn plain(r: &mut Raster, silhouette: bool) {
    for (x, y) in r.bounds().unwrap_or(IRect::EMPTY).iter() {
        let c = r.get_pixel(x, y);
        let v = if silhouette { 0x10 } else { (oklab(c)[0].clamp(0.0, 1.0) * 255.0).round() as u8 };
        r.set_pixel(x, y, Rgba8::new(v, v, v, c.a));
    }
}

/// Lays the frame before, in red, and the one after, in blue, where `r` is see-through.
pub(super) fn ghosts(r: &mut Raster, before: Option<&Raster>, after: Option<&Raster>) {
    for (x, y) in r.rect().iter() {
        if r.get_pixel(x, y).a > 0 {
            continue;
        }
        let there = |g: Option<&Raster>| g.is_some_and(|g| g.get_pixel(x, y).a >= 128);
        let c = match (there(before), there(after)) {
            (true, true) => Rgba8::new(0xb0, 0x40, 0xd0, 0x90),
            (true, false) => Rgba8::new(0xff, 0x40, 0x40, 0x90),
            (false, true) => Rgba8::new(0x30, 0x70, 0xff, 0x90),
            _ => continue,
        };
        r.set_pixel(x, y, c);
    }
}

// ---- shading

pub(super) const LIGHTS: [&str; 9] =
    ["top_left", "top", "top_right", "left", "front", "right", "bottom_left", "bottom", "bottom_right"];

/// Where the light comes from, as a direction on the canvas.
fn light_of(word: &str) -> (f32, f32) {
    let x = if word.ends_with("left") { -1.0 } else { f32::from(u8::from(word.ends_with("right"))) };
    let y = if word.starts_with("top") { -1.0 } else { f32::from(u8::from(word.starts_with("bottom"))) };
    let long = f32::hypot(x, y).max(1.0);
    (x / long, y / long)
}

/// The pixels of `r` to shade, in pieces that hang together by their sides.
fn pieces(r: &Raster, only: Option<Rgba8>) -> Vec<Vec<(i32, i32)>> {
    let b = r.bounds().unwrap_or(IRect::EMPTY).intersect(&r.rect());
    let wanted = |x: i32, y: i32| {
        let c = r.get_pixel(x, y);
        c.a >= 128 && only.is_none_or(|o| c == o)
    };
    let mut left: HashSet<(i32, i32)> = b.iter().filter(|&(x, y)| wanted(x, y)).collect();
    let mut out = Vec::new();
    for seed in b.iter() {
        if !left.remove(&seed) {
            continue;
        }
        let (mut piece, mut k) = (vec![seed], 0);
        while k < piece.len() {
            let (x, y) = piece[k];
            piece.extend(SIDES.iter().map(|(dx, dy)| (x + dx, y + dy)).filter(|p| left.remove(p)));
            k += 1;
        }
        out.push(piece);
    }
    out
}

const SIDES: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// How lit each pixel of a piece is, 0 to 1, as though it bulged toward the viewer: a disc is a ball, a bar a pipe.
///
/// The height is found by laying a sheet over the piece (Poisson's equation, 0 at its edge); over a disc of radius R
/// four times it is R² - r², the square of a ball's height, whose slope gives the ball's own normals.
fn rounded(piece: &[(i32, i32)], light: (f32, f32)) -> Vec<f32> {
    let b = piece.iter().fold(IRect::EMPTY, |b, &(x, y)| {
        let p = IRect::new(x, y, 1, 1);
        if b.is_empty() {
            p
        } else {
            b.union(&p)
        }
    });
    let b = b.expand(1);
    let w = b.w as usize;
    let at = |x: i32, y: i32| (y - b.y) as usize * w + (x - b.x) as usize;
    let mut h = vec![0.0f32; w * b.h as usize];
    let mut inside: Vec<usize> = piece.iter().map(|&(x, y)| at(x, y)).collect();
    inside.sort_unstable();
    // (over-relaxed, so that the passes it takes grow with the piece's width and not its area)
    let across = b.w.min(b.h) as f32;
    let push = 2.0 / (1.0 + (std::f32::consts::PI / across).sin());
    for _ in 0..(across as usize * 4 + 20).min(2000) {
        for &i in &inside {
            let want = (h[i - 1] + h[i + 1] + h[i - w] + h[i + w] + 1.0) / 4.0;
            h[i] += push * (want - h[i]);
        }
    }
    let lit: Vec<f32> = piece
        .iter()
        .map(|&(x, y)| {
            let i = at(x, y);
            let (nx, ny, nz) = (h[i - 1] - h[i + 1], h[i - w] - h[i + w], (4.0 * h[i]).max(0.0).sqrt());
            (nx * light.0 + ny * light.1 + nz) / (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6)
        })
        .collect();
    // the darkest pixel to the lightest, as far as the ramp goes
    let (lo, hi) = lit.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    // (bent, or half a ball would be its lightest color; and in steps, so that two pixels alike but for the last
    // decimals are in the same band)
    let step = |t: f32| (t.powf(1.6) * 4096.0).round() / 4096.0;
    lit.iter().map(|v| if hi - lo < 1e-4 { 0.5 } else { step((v - lo) / (hi - lo)) }).collect()
}

/// A flat piece with a rim `deep` pixels wide, light on the side toward the light and dark on the other.
fn beveled(piece: &[(i32, i32)], light: (f32, f32), deep: u32) -> Vec<f32> {
    let mut left: HashSet<(i32, i32)> = piece.iter().copied().collect();
    let mut lit: HashMap<(i32, i32), f32> = HashMap::new();
    for _ in 0..deep {
        let rim: Vec<((i32, i32), f32)> = left
            .iter()
            .filter_map(|&(x, y)| {
                let open: Vec<_> = SIDES.iter().filter(|(dx, dy)| !left.contains(&(x + dx, y + dy))).collect();
                let toward: f32 = open.iter().map(|(dx, dy)| *dx as f32 * light.0 + *dy as f32 * light.1).sum();
                (!open.is_empty()).then_some(((x, y), toward))
            })
            .collect();
        for (p, toward) in rim {
            left.remove(&p);
            let level = if toward.abs() < 0.3 { 0.5 } else { f32::from(u8::from(toward > 0.0)) };
            lit.insert(p, level);
        }
    }
    piece.iter().map(|p| lit.get(p).copied().unwrap_or(0.5)).collect()
}

/// Gives a pixel that stands alone among its piece's bands the band most of its neighbors have.
fn settle(bands: &mut HashMap<(i32, i32), usize>) {
    let lone: Vec<((i32, i32), usize)> = bands
        .iter()
        .filter_map(|(&(x, y), &b)| {
            let near: Vec<usize> = SIDES.iter().filter_map(|(dx, dy)| bands.get(&(x + dx, y + dy)).copied()).collect();
            if near.len() < 2 || near.contains(&b) {
                return None;
            }
            let most = near.iter().copied().max_by_key(|n| (near.iter().filter(|m| *m == n).count(), *n))?;
            Some(((x, y), most))
        })
        .collect();
    bands.extend(lone);
}

/// A shadow and a light for `base`: the shadow toward blue, the light toward yellow, as painters shift them.
fn tones(base: Rgba8) -> [Rgba8; 3] {
    let [l, a, b] = oklab(base);
    [from_oklab([l * 0.72, a, b - 0.025]), base, from_oklab([l + (1.0 - l) * 0.35, a * 0.9, b + 0.025])]
}

pub(super) fn shade(s: &mut Session, a: &Args) -> Result<Reply> {
    let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
    let only = a.color(s, "only")?;
    let form = a.word("form", &["round", "bevel"])?;
    let deep = a.whole("size", 1, 256)?;
    if deep.is_some() && form != "bevel" {
        bail!("\"size\" is how wide a bevel's rim is: a round form has none");
    }
    let light = light_of(a.word("light", &LIGHTS)?);
    if form == "bevel" && light == (0.0, 0.0) {
        bail!("a bevel needs its light from a side: \"front\" would light its whole rim alike");
    }
    let style = a.word("style", &STYLES)?;
    let ramp = match colors_arg(s, a, 2, 8)? {
        Some(c) => c,
        None => {
            // the color there is most of, with a shadow and a light made for it
            let mut many: HashMap<Rgba8, usize> = HashMap::new();
            for r in layers.iter().map(|&i| &s.state().layers[i].raster) {
                pieces(r, only).iter().flatten().for_each(|p| *many.entry(r.get_pixel(p.0, p.1)).or_default() += 1);
            }
            let base = many.into_iter().max_by_key(|(c, n)| (*n, c.to_array())).map(|(c, _)| c);
            let base = base.ok_or_else(|| anyhow!("there is nothing there to shade: draw the flat shape first"))?;
            if s.state().palette_lock {
                bail!(
                    "the palette is locked, so no colors can be made for the shading: give \"colors\", darkest first"
                );
            }
            let made = tones(base.with_alpha(255));
            let fresh = |c: &&Rgba8| s.state().palette.index_of(**c).is_none();
            let new: Vec<Rgba8> = made.iter().filter(fresh).copied().collect();
            if !s.state().palette.is_empty() {
                new.iter().for_each(|c| {
                    s.doc.state_mut().palette.add_unique(*c);
                });
            }
            made.to_vec()
        }
    };
    if ramp.iter().any(|c| c.a == 0) {
        bail!("\"colors\" are what it is shaded in, darkest first: \"transparent\" is not one");
    }
    let mut shaded = (0, 0);
    let done = s.each_cel(&layers, &frames, |d, i| {
        for piece in pieces(&d.layers[i].raster, only) {
            let lit = match form {
                "bevel" => beveled(&piece, light, deep.unwrap_or(1)),
                _ => rounded(&piece, light),
            };
            let mut bands: HashMap<(i32, i32), usize> =
                piece.iter().zip(lit).map(|(&(x, y), t)| ((x, y), band(t, ramp.len(), style, x, y))).collect();
            if style == "hard" && form == "round" {
                settle(&mut bands);
            }
            shaded.0 += 1;
            shaded.1 += set_pixels(d, i, bands.into_iter().map(|(p, b)| (p, ramp[b])));
        }
        Ok(())
    })?;
    if shaded.1 == 0 {
        bail!(
            "there is nothing there to shade: draw the flat shape first{}",
            if only.is_some() { ", in the color \"only\" names" } else { "" }
        );
    }
    let named = |c: &Rgba8| match s.state().palette.index_of(*c).and_then(letter) {
        Some(l) => format!("{l} {}", c.to_hex()),
        None => c.to_hex(),
    };
    let text = format!(
        "Shaded {} in {}{}, dark to light: {}.\n{}",
        count(shaded.1, "pixel"),
        count(shaded.0, "piece"),
        cels_said(done, layers.len()),
        list_said(ramp.iter().map(named)),
        describe_all(s, &layers)
    );
    Ok(Reply::edit("Shade", text))
}

// ---- stamping

pub(super) fn stamp(s: &mut Session, a: &Args) -> Result<Reply> {
    let bad = || anyhow!("\"at\" is where the copy's top left pixel goes: [x, y], or a list of them");
    let at = a.need("at")?;
    let places: Vec<[i32; 2]> = match wholes::<2>(at) {
        Some(p) => vec![p],
        None => at
            .as_array()
            .filter(|l| !l.is_empty())
            .and_then(|l| l.iter().map(wholes::<2>).collect::<Option<_>>())
            .ok_or_else(bad)?,
    };
    if places.len() > 4096 {
        bail!("{} are too many copies at once", places.len());
    }
    let from = s.layer(a, "from")?;
    let mut d = s.state().clone();
    if let Some(f) = a.whole("from_frame", 1, d.frame_count() as u32)? {
        d.set_frame(f as usize - 1);
    }
    let flat = qsketch_core::composite::flatten(&alone(&d, from));
    let whole = flat.bounds().map(|b| b.intersect(&d.rect())).filter(|b| !b.is_empty());
    let region = match rect_arg(a, "region")? {
        Some(r) => r.intersect(&d.rect()),
        None => whole.ok_or_else(|| anyhow!("{:?} is empty, so there is nothing to copy", d.layers[from].name()))?,
    };
    // (its pixels as they are, before the layer's opacity, when it has its own)
    let mut piece = if d.layers[from].owns_pixels() { d.layers[from].raster.crop(region) } else { flat.crop(region) };
    let flip = a.word("flip", &["none", "h", "v", "both"])?;
    if matches!(flip, "h" | "both") {
        piece = piece.flipped_h();
    }
    if matches!(flip, "v" | "both") {
        piece = piece.flipped_v();
    }
    match a.whole("turn", 0, 270)?.unwrap_or(0) {
        0 => {}
        t if t % 90 == 0 => piece = piece.rotated(t / 90),
        t => bail!("\"turn\" is 90, 180 or 270, not {t}: transform turns by any angle"),
    }
    let mut swaps = Vec::new();
    if let Some(v) = a.get("swap") {
        let map = v.as_object().ok_or_else(|| anyhow!("\"swap\" is {{\"FROM\": TO, ...}}, each a color"))?;
        for (k, v) in map {
            swaps.push((s.color(&json!(k))?, s.color(v)?));
        }
    }
    let pixels: Dots = piece
        .rect()
        .iter()
        .map(|(x, y)| ((x, y), piece.get_pixel(x, y)))
        .filter(|(_, c)| c.a > 0)
        .map(|(p, c)| (p, swaps.iter().find(|(f, _)| *f == c).map_or(c, |(_, to)| *to)))
        .collect();
    if pixels.is_empty() {
        bail!("there is nothing in {} of {:?} to copy", rect_said(region), d.layers[from].name());
    }
    let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
    let mut set = 0;
    let done = s.each_cel(&layers, &frames, |d, i| {
        for [left, top] in &places {
            set += set_pixels(d, i, pixels.iter().map(|((x, y), c)| ((left + x, top + y), *c)));
        }
        Ok(())
    })?;
    if set == 0 {
        bail!("every copy falls outside the canvas or the selection");
    }
    if set < pixels.len() * places.len() * done {
        s.notes.push("some of it fell outside the canvas, the selection or the layer's locked transparency".into());
    }
    let text = format!(
        "Copied {} to {}{}.\n{}",
        rect_said(region),
        count(places.len(), "place"),
        cels_said(done, layers.len()),
        describe_all(s, &layers)
    );
    Ok(Reply::edit("Stamp", text))
}

// ---- text

/// The font "medium", from the space to `~`: seven rows a glyph, five bits a row.
#[rustfmt::skip]
const MEDIUM: [[u8; 7]; 95] = [
    [0; 7], [4, 4, 4, 4, 4, 0, 4], [10, 10, 10, 0, 0, 0, 0], [10, 10, 31, 10, 31, 10, 10],
    [4, 15, 20, 14, 5, 30, 4], [24, 25, 2, 4, 8, 19, 3], [12, 18, 20, 8, 21, 18, 13], [4, 4, 8, 0, 0, 0, 0],
    [2, 4, 8, 8, 8, 4, 2], [8, 4, 2, 2, 2, 4, 8], [0, 4, 21, 14, 21, 4, 0], [0, 4, 4, 31, 4, 4, 0],
    [0, 0, 0, 0, 12, 4, 8], [0, 0, 0, 14, 0, 0, 0], [0, 0, 0, 0, 0, 12, 12], [0, 1, 2, 4, 8, 16, 0],
    [14, 17, 19, 21, 25, 17, 14], [4, 12, 4, 4, 4, 4, 14], [14, 17, 1, 2, 4, 8, 31], [31, 2, 4, 2, 1, 17, 14],
    [2, 6, 10, 18, 31, 2, 2], [31, 16, 30, 1, 1, 17, 14], [6, 8, 16, 30, 17, 17, 14], [31, 1, 2, 4, 8, 8, 8],
    [14, 17, 17, 14, 17, 17, 14], [14, 17, 17, 15, 1, 2, 12], [0, 12, 12, 0, 12, 12, 0], [0, 12, 12, 0, 12, 4, 8],
    [2, 4, 8, 16, 8, 4, 2], [0, 0, 31, 0, 31, 0, 0], [8, 4, 2, 1, 2, 4, 8], [14, 17, 1, 2, 4, 0, 4],
    [14, 17, 1, 13, 21, 21, 14], [14, 17, 17, 17, 31, 17, 17], [30, 17, 17, 30, 17, 17, 30], [14, 17, 16, 16, 16, 17, 14],
    [28, 18, 17, 17, 17, 18, 28], [31, 16, 16, 30, 16, 16, 31], [31, 16, 16, 30, 16, 16, 16], [14, 17, 16, 23, 17, 17, 15],
    [17, 17, 17, 31, 17, 17, 17], [14, 4, 4, 4, 4, 4, 14], [7, 2, 2, 2, 2, 18, 12], [17, 18, 20, 24, 20, 18, 17],
    [16, 16, 16, 16, 16, 16, 31], [17, 27, 21, 21, 17, 17, 17], [17, 17, 25, 21, 19, 17, 17], [14, 17, 17, 17, 17, 17, 14],
    [30, 17, 17, 30, 16, 16, 16], [14, 17, 17, 17, 21, 18, 13], [30, 17, 17, 30, 20, 18, 17], [15, 16, 16, 14, 1, 1, 30],
    [31, 4, 4, 4, 4, 4, 4], [17, 17, 17, 17, 17, 17, 14], [17, 17, 17, 17, 17, 10, 4], [17, 17, 17, 21, 21, 21, 10],
    [17, 17, 10, 4, 10, 17, 17], [17, 17, 17, 10, 4, 4, 4], [31, 1, 2, 4, 8, 16, 31], [14, 8, 8, 8, 8, 8, 14],
    [0, 16, 8, 4, 2, 1, 0], [14, 2, 2, 2, 2, 2, 14], [4, 10, 17, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 31],
    [8, 4, 2, 0, 0, 0, 0], [0, 0, 14, 1, 15, 17, 15], [16, 16, 22, 25, 17, 17, 30], [0, 0, 14, 16, 16, 17, 14],
    [1, 1, 13, 19, 17, 17, 15], [0, 0, 14, 17, 31, 16, 14], [6, 9, 8, 28, 8, 8, 8], [0, 15, 17, 17, 15, 1, 14],
    [16, 16, 22, 25, 17, 17, 17], [4, 0, 12, 4, 4, 4, 14], [2, 0, 6, 2, 2, 18, 12], [16, 16, 18, 20, 24, 20, 18],
    [12, 4, 4, 4, 4, 4, 14], [0, 0, 26, 21, 21, 17, 17], [0, 0, 22, 25, 17, 17, 17], [0, 0, 14, 17, 17, 17, 14],
    [0, 0, 30, 17, 30, 16, 16], [0, 0, 13, 19, 15, 1, 1], [0, 0, 22, 25, 16, 16, 16], [0, 0, 14, 16, 14, 1, 30],
    [8, 8, 28, 8, 8, 9, 6], [0, 0, 17, 17, 17, 19, 13], [0, 0, 17, 17, 17, 10, 4], [0, 0, 17, 17, 21, 21, 10],
    [0, 0, 17, 10, 4, 10, 17], [0, 0, 17, 17, 15, 1, 14], [0, 0, 31, 2, 4, 8, 31], [2, 4, 4, 8, 4, 4, 2],
    [4, 4, 4, 4, 4, 4, 4], [8, 4, 4, 2, 4, 4, 8], [0, 0, 8, 21, 2, 0, 0],
];

/// The font "small": five rows a glyph, an octal digit a row. Its small letters are its capitals.
const SMALL: &str =
    "A25755 B65656 C34443 D65556 E74647 F74644 G34553 H55755 I72227 J11152 K55655 L44447 M57755 N65555 \
    O25552 P65644 Q25563 R65655 S34216 T72222 U55557 V55552 W55775 X55255 Y55222 Z71247 075557 126227 271747 371717 \
    455711 574717 674757 771222 875757 975717 .00002 !22202 ?61202 ,00024 :02020 ;02024 -00700 +02720 /11244 '22000 \
    \"55000 (12221 )42224 =07070 *05250 %51245 #57575 _00007 <12421 >42124 [64446 ]62226 |22222 &25256";

/// A letter's rows of bits, its columns at the left and the right that are empty taken off, and how wide it is.
fn glyph(c: char, small: bool) -> Option<(Vec<u8>, u32)> {
    if c == ' ' {
        return Some((Vec::new(), if small { 2 } else { 3 }));
    }
    let mut rows: Vec<u8> = if small {
        let up = c.to_ascii_uppercase();
        SMALL.split(' ').find(|g| g.starts_with(up))?.bytes().skip(1).map(|b| b - b'0').collect()
    } else {
        MEDIUM.get((c as usize).checked_sub(32)?)?.to_vec()
    };
    let any = rows.iter().fold(0, |a, b| a | b);
    rows.iter_mut().for_each(|r| *r >>= any.trailing_zeros());
    Some((rows, 8 - (any >> any.trailing_zeros()).leading_zeros()))
}

pub(super) fn draw_text(s: &mut Session, a: &Args) -> Result<Reply> {
    let words = a.str("text")?.unwrap_or("");
    if words.trim().is_empty() {
        bail!("\"text\" is what to write");
    }
    let color = a.color(s, "color")?.ok_or_else(|| anyhow!("draw_text needs a \"color\""))?;
    let (outline, shadow) = (a.color(s, "outline")?, a.color(s, "shadow")?);
    let small = a.word("font", &["medium", "small"])? == "small";
    let scale = a.whole("scale", 1, 64)?.unwrap_or(1) as i32;
    let spacing = a.whole("spacing", 0, 64)?.unwrap_or(1);
    let tall = if small { 5 } else { 7 };
    let align = a.word("align", &["left", "center", "right"])?;
    let [ax, ay] = a.point("at")?.unwrap_or([0, 0]);
    let mut ink: HashSet<(i32, i32)> = HashSet::new();
    let mut box_ = IRect::EMPTY;
    for (row, line) in words.lines().enumerate() {
        let glyphs = line
            .chars()
            .map(|c| {
                glyph(c, small)
                    .ok_or_else(|| anyhow!("the font has no {c:?}: it has plain English letters, digits and signs"))
            })
            .collect::<Result<Vec<_>>>()?;
        let gaps = spacing * (glyphs.len() as u32).saturating_sub(1);
        let wide = (glyphs.iter().map(|g| g.1).sum::<u32>() + gaps) as i32 * scale;
        let left = match align {
            "center" => ax - wide / 2,
            "right" => ax - wide + 1,
            _ => ax,
        };
        let top = ay + row as i32 * (tall + 2) * scale;
        let here = IRect::new(left, top, wide.max(1), tall * scale);
        box_ = if box_.is_empty() { here } else { box_.union(&here) };
        let mut x = left;
        for (rows, w) in glyphs {
            for (gy, bits) in rows.iter().enumerate() {
                for gx in (0..w).filter(|gx| bits >> (w - 1 - gx) & 1 == 1) {
                    let (px, py) = (x + gx as i32 * scale, top + gy as i32 * scale);
                    ink.extend((0..scale).flat_map(|dy| (0..scale).map(move |dx| (px + dx, py + dy))));
                }
            }
            x += (w + spacing) as i32 * scale;
        }
    }
    // the ink over its outline over their shadow
    let mut pixels: HashMap<(i32, i32), Rgba8> = HashMap::new();
    let mut body = ink.clone();
    if let Some(c) = outline {
        for (x, y) in &ink {
            body.extend((-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy))));
        }
        pixels.extend(body.iter().map(|p| (*p, c)));
    }
    if let Some(c) = shadow {
        let cast: Vec<_> = body.iter().map(|(x, y)| (x + scale, y + scale)).filter(|p| !body.contains(p)).collect();
        pixels.extend(cast.into_iter().map(|p| (p, c)));
    }
    pixels.extend(ink.iter().map(|p| (*p, color)));
    let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
    if [Some(color), outline, shadow].iter().flatten().any(|c| c.a == 0) {
        can_clear(s, &layers)?;
    }
    let canvas = s.state().rect();
    let off = pixels.keys().filter(|p| !canvas.contains(p.0, p.1)).count();
    if off == pixels.len() {
        bail!("the text falls outside the canvas, which is {} x {}", canvas.w, canvas.h);
    }
    if off > 0 {
        s.notes.push(format!(
            "{} of it fell outside the canvas, which is {} x {}",
            count(off, "pixel"),
            canvas.w,
            canvas.h
        ));
    }
    let done = s.each_cel(&layers, &frames, |d, i| {
        set_pixels(d, i, pixels.iter().map(|(p, c)| (*p, *c)));
        Ok(())
    })?;
    let on = cels_said(done, layers.len());
    let text = format!("Wrote it in {}{on}.\n{}", rect_said(box_), describe_all(s, &layers));
    Ok(Reply::edit("Text", text))
}

// ---- curves (draw_shape's "curve")

/// A smooth line through `points`, `width` across at its start and `end` at its end.
pub(super) fn curve_mask(w: u32, h: u32, points: &[[i32; 2]], width: u32, end: u32) -> Mask {
    let p = |i: i32| {
        let [x, y] = points[i.clamp(0, points.len() as i32 - 1) as usize];
        (x as f32, y as f32)
    };
    // Catmull and Rom's spline, in steps of less than a pixel
    let mut path: Vec<(f32, f32)> = Vec::new();
    for i in 0..points.len() as i32 - 1 {
        let (a, b, c, d) = (p(i - 1), p(i), p(i + 1), p(i + 2));
        let steps = (f32::hypot(c.0 - b.0, c.1 - b.1) * 4.0).ceil().clamp(1.0, 100_000.0) as i32;
        let on = |t: f32, a: f32, b: f32, c: f32, d: f32| {
            b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        };
        path.extend((0..steps).map(|k| {
            let t = k as f32 / steps as f32;
            (on(t, a.0, b.0, c.0, d.0), on(t, a.1, b.1, c.1, d.1))
        }));
    }
    path.push(p(points.len() as i32 - 1));
    let mut m = Mask::new(w, h);
    let mut set = |x: i32, y: i32| {
        if x >= 0 && y >= 0 && x < w as i32 && y < h as i32 {
            m.set(x, y, 255);
        }
    };
    if width == 1 && end == 1 {
        // one pixel wide, and no corner pixels that would double it
        let mut line: Vec<(i32, i32)> = Vec::new();
        for q in path.iter().map(|(x, y)| (x.round() as i32, y.round() as i32)) {
            if line.last() == Some(&q) {
                continue;
            }
            if let [.., a, b] = line[..] {
                if (q.0 - a.0).abs() == 1 && (q.1 - a.1).abs() == 1 && (b.0 == a.0 || b.1 == a.1) {
                    line.pop();
                }
            }
            line.push(q);
        }
        line.into_iter().for_each(|(x, y)| set(x, y));
    } else {
        let last = path.len().max(2) as f32 - 1.0;
        for (k, (x, y)) in path.iter().enumerate() {
            let r = (width as f32 + (end as f32 - width as f32) * k as f32 / last) / 2.0;
            // (an even width is centered on the pixels' edges)
            let (cx, cy) = if width % 2 == 0 && end == width { (x + 0.5, y + 0.5) } else { (*x, *y) };
            for py in (cy - r).floor() as i32..=(cy + r).ceil() as i32 {
                for px in (cx - r).floor() as i32..=(cx + r).ceil() as i32 {
                    if f32::hypot(px as f32 - cx, py as f32 - cy) <= r.max(0.5) {
                        set(px, py);
                    }
                }
            }
        }
    }
    m.recompute_bounds();
    m
}

// ---- the check

/// How many places a finding lists.
const LISTED: usize = 12;

fn places(at: &[(i32, i32)]) -> String {
    let more = if at.len() > LISTED { format!(" and {} more", at.len() - LISTED) } else { String::new() };
    at.iter().take(LISTED).map(|(x, y)| format!("({x}, {y})")).collect::<Vec<_>>().join(" ") + &more
}

pub(super) fn check_art(s: &mut Session, a: &Args) -> Result<Reply> {
    let mut d = s.state().clone();
    d.sync_cels();
    if a.get("layer").is_some() {
        d = alone(&d, s.layer(a, "layer")?);
        s.notes.clear();
    }
    let region = match rect_arg(a, "region")? {
        Some(r) => r.intersect(&d.rect()),
        None => d.rect(),
    };
    if region.area() > 1 << 20 {
        bail!("that is too large to go over pixel by pixel: name a \"region\" of up to 1024 x 1024");
    }
    let frames = frames_arg(s, a)?;
    let mut out = Vec::new();
    let mut seen: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut boxes = Vec::new();
    for &f in &frames {
        let r = qsketch_core::anim::render_frame(&d, f).crop(region);
        if frames.len() > 1 {
            let bytes = r.to_rgba();
            match seen.iter().find(|(_, b)| *b == bytes) {
                Some((same, _)) => out.push(format!("Frame {} is the same as frame {}.", f + 1, same + 1)),
                None => seen.push((f, bytes)),
            }
            boxes.push((f, r.bounds()));
            out.push(format!("Frame {}:", f + 1));
        }
        out.extend(findings(&r, region, &d.palette));
    }
    if frames.len() > 1 {
        let feet: Vec<String> = boxes
            .iter()
            .map(|(f, b)| match b {
                Some(b) => format!(
                    "{}: x {} to {}, y {} to {}",
                    f + 1,
                    region.x + b.x,
                    region.x + b.right() - 1,
                    region.y + b.y,
                    region.y + b.bottom() - 1
                ),
                None => format!("{}: empty", f + 1),
            })
            .collect();
        out.push(format!("What each frame covers (does it jump, do the feet stay down?):\n  {}", feet.join("\n  ")));
    }
    Ok(Reply::text(out.join("\n")))
}

/// What there is to say about a picture whose top left pixel is `region`'s.
fn findings(r: &Raster, region: IRect, palette: &Palette) -> Vec<String> {
    let Some(b) = r.bounds() else { return vec!["It is empty.".into()] };
    let at = |x: i32, y: i32| r.get_pixel(x, y);
    let solid = |x: i32, y: i32| at(x, y).a > 0;
    let moved = |list: Vec<(i32, i32)>| list.iter().map(|(x, y)| (x + region.x, y + region.y)).collect::<Vec<_>>();
    let pixels: Vec<(i32, i32)> = b.iter().filter(|&(x, y)| solid(x, y)).collect();
    let mut colors: BTreeMap<[u8; 4], usize> = BTreeMap::new();
    pixels.iter().for_each(|&(x, y)| *colors.entry(at(x, y).to_array()).or_default() += 1);
    let mut out = vec![format!(
        "{} in {}, {}.",
        count(pixels.len(), "pixel"),
        count(colors.len(), "color"),
        rect_said(IRect::new(b.x + region.x, b.y + region.y, b.w, b.h))
    )];
    let start = out.len();
    // (a dither or a texture has these by the hundred, and means them)
    let texture = (pixels.len() / 50).max(24);
    let mut say = |what: &str, list: Vec<(i32, i32)>| {
        if list.len() > texture {
            out.push(format!(
                "- {what}: {}, as in a dither or a texture; \"layer\" or \"region\" looks at one part",
                list.len()
            ));
        } else if !list.is_empty() {
            out.push(format!("- {what}: {}", places(&moved(list))));
        }
    };
    say(
        "Half see-through pixels, which look soft at the edges",
        pixels.iter().copied().filter(|&(x, y)| at(x, y).a < 255).collect(),
    );
    let around = |x: i32, y: i32| {
        (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy))).filter(move |p| *p != (x, y))
    };
    say(
        "Lone pixels, no neighbor of their color (dirt, unless they are eyes or glints)",
        pixels.iter().copied().filter(|&(x, y)| !around(x, y).any(|(i, j)| at(i, j) == at(x, y))).collect(),
    );
    say(
        "Pinholes, one see-through pixel shut in on all sides",
        b.iter().filter(|&(x, y)| !solid(x, y) && SIDES.iter().all(|(dx, dy)| solid(x + dx, y + dy))).collect(),
    );
    // A line's corner pixel that doubles it: joined to two that already touch by their corners, on a line one pixel
    // wide. A square corner is meant when both its arms are long.
    let run = |x: i32, y: i32, dx: i32, dy: i32| (1..=3).take_while(|k| at(x + dx * k, y + dy * k) == at(x, y)).count();
    say(
        "Corners that make a one-pixel line look doubled (jagged): take them out",
        pixels
            .iter()
            .copied()
            .filter(|&(x, y)| {
                let c = at(x, y);
                let arm = |dx: i32, dy: i32| at(x + dx, y + dy) == c;
                [(1, 1), (1, -1), (-1, 1), (-1, -1)].iter().any(|&(dx, dy)| {
                    arm(dx, 0)
                        && arm(0, dy)
                        && !arm(-dx, 0)
                        && !arm(0, -dy)
                        && !arm(dx, dy)
                        && !arm(-dx, -dy)
                        && run(x, y, dx, 0).min(run(x, y, 0, dy)) < 2
                        // (the line goes on past each arm)
                        && around(x + dx, y).filter(|&(i, j)| at(i, j) == c).count() >= 2
                        && around(x, y + dy).filter(|&(i, j)| at(i, j) == c).count() >= 2
                })
            })
            .collect(),
    );
    // nearly the same on both sides of its middle, but not quite
    let across = |x: i32| b.x + b.right() - 1 - x;
    let odd: Vec<(i32, i32)> = b.iter().filter(|&(x, y)| x < across(x) && at(x, y) != at(across(x), y)).collect();
    if !odd.is_empty() && odd.len() * 12 <= pixels.len() {
        say("Nearly the same left and right; these differ from their mirror image (fine for shading)", odd);
    }
    let named = |c: &[u8; 4]| {
        let c = Rgba8::from_array(*c);
        palette.index_of(c).and_then(letter).map_or(c.to_hex(), |l| format!("{l} {}", c.to_hex()))
    };
    if colors.len() <= 64 {
        let list: Vec<&[u8; 4]> = colors.keys().collect();
        let mut close = Vec::new();
        for (i, one) in list.iter().enumerate() {
            for two in &list[i + 1..] {
                let (p, q) = (oklab(Rgba8::from_array(**one)), oklab(Rgba8::from_array(**two)));
                if p.iter().zip(q).map(|(p, q)| (p - q) * (p - q)).sum::<f32>().sqrt() < 0.03 {
                    close.push(format!("{} and {}", named(one), named(two)));
                }
            }
        }
        if !close.is_empty() {
            out.push(format!("- Colors too alike to tell apart: {}", close.join("; ")));
        }
    }
    let stray: Vec<String> = colors
        .keys()
        .filter(|c| !palette.is_empty() && palette.index_of(Rgba8::from_array(**c)).is_none())
        .map(named)
        .collect();
    if !stray.is_empty() {
        let more = if stray.len() > LISTED { format!(" and {} more", stray.len() - LISTED) } else { String::new() };
        out.push(format!("- Colors not in the palette: {}{more}", stray[..stray.len().min(LISTED)].join(", ")));
    }
    if colors.len() > 32 {
        out.push("- Many colors for pixel art: apply_filter palettize brings them to the palette's".into());
    }
    if out.len() == start {
        out.push("Nothing stands out.".into());
    }
    out
}
