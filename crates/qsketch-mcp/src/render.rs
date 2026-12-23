//! The pictures an agent is given to look at: the document over a checkerboard, enlarged by whole pixels, with the pixel
//! grid and its coordinates written along the edges when asked for.

use anyhow::Result;
use qsketch_core::io::image_io;
use qsketch_core::{IRect, Mask, Raster, Rgba8};

/// What lies under see-through pixels.
#[derive(Clone, Copy)]
pub enum Backdrop {
    Checker,
    Flat(Rgba8),
}

/// How large a picture is drawn: `Up(n)` makes a pixel `n` across, `Down(n)` averages `n` by `n` pixels into one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    Up(u32),
    Down(u32),
}

impl Zoom {
    /// The largest that keeps `w` by `h` within `most` on its longer side.
    pub fn fit(w: u32, h: u32, most: u32) -> Zoom {
        let long = w.max(h).max(1);
        if long <= most {
            Zoom::Up((most / long).min(64))
        } else {
            Zoom::Down(long.div_ceil(most))
        }
    }

    pub fn size(self, n: u32) -> u32 {
        match self {
            Zoom::Up(z) => n * z,
            Zoom::Down(z) => n.div_ceil(z),
        }
    }

    pub fn said(self) -> String {
        match self {
            Zoom::Up(1) => "at its own size".into(),
            Zoom::Up(z) => format!("{z} times enlarged"),
            Zoom::Down(z) => format!("at 1/{z} of its size"),
        }
    }
}

/// The space along the top and the left that the coordinates are written in.
pub const MARGIN: u32 = 26;
const PAPER: [u8; 3] = [0x20, 0x22, 0x28];
const INK: Rgba8 = Rgba8::rgb(0xe8, 0xea, 0xf0);

/// An opaque picture being drawn.
pub struct Sheet {
    pub w: u32,
    pub h: u32,
    px: Vec<[u8; 3]>,
}

/// The digits, three pixels by five: a row is three bits.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// Each of a digit's pixels is this many across.
const INKED: i32 = 2;

fn text_width(n: u32) -> i32 {
    n.to_string().len() as i32 * 4 * INKED - INKED
}

impl Sheet {
    pub fn new(w: u32, h: u32) -> Sheet {
        Sheet { w, h, px: vec![PAPER; (w * h) as usize] }
    }

    /// Lays `c` over the pixel at (`x`, `y`), `strength` of it.
    fn lay(&mut self, x: i32, y: i32, c: Rgba8, strength: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let k = c.a as f32 / 255.0 * strength;
        let p = &mut self.px[(y as u32 * self.w + x as u32) as usize];
        for (p, c) in p.iter_mut().zip([c.r, c.g, c.b]) {
            *p = (*p as f32 + (c as f32 - *p as f32) * k).round() as u8;
        }
    }

    pub fn number(&mut self, n: u32, x: i32, y: i32) {
        for (i, d) in n.to_string().bytes().enumerate() {
            for (row, bits) in DIGITS[(d - b'0') as usize].iter().enumerate() {
                for col in (0..3).filter(|c| bits >> (2 - c) & 1 == 1) {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let left = x + (i as i32 * 4 + col) * INKED;
                        self.lay(left + dx, y + row as i32 * INKED + dy, INK, 1.0);
                    }
                }
            }
        }
    }

    /// Draws `r` with its top left corner at (`left`, `top`).
    pub fn picture(&mut self, r: &Raster, left: u32, top: u32, zoom: Zoom, backdrop: Backdrop) {
        let (w, h) = (r.width() as i32, r.height() as i32);
        for y in 0..zoom.size(r.height()) as i32 {
            for x in 0..zoom.size(r.width()) as i32 {
                let c = match zoom {
                    Zoom::Up(z) => r.get_pixel(x / z as i32, y / z as i32),
                    Zoom::Down(z) => {
                        let z = z as i32;
                        let cell = IRect::new(x * z, y * z, z, z).intersect(&IRect::new(0, 0, w, h));
                        average(r, cell)
                    }
                };
                let under = match backdrop {
                    Backdrop::Flat(c) => c,
                    Backdrop::Checker if (x / 8 + y / 8) % 2 == 0 => Rgba8::rgb(0x9a, 0x9a, 0xa0),
                    Backdrop::Checker => Rgba8::rgb(0x82, 0x82, 0x88),
                };
                let (px, py) = (x + left as i32, y + top as i32);
                self.lay(px, py, under, 1.0);
                self.lay(px, py, c, 1.0);
            }
        }
    }

    /// Lines between the pixels of the `region` drawn at (`left`, `top`): a faint one round every pixel when they are
    /// large enough, a strong one every `every`; and the coordinates of the strong ones along the edges.
    pub fn grid(&mut self, region: IRect, left: u32, top: u32, z: u32, every: u32) {
        let (left, top, z, every) = (left as i32, top as i32, z as i32, every as i32);
        let (right, bottom) = (left + region.w * z, top + region.h * z);
        for vertical in [true, false] {
            let (first, n) = if vertical { (region.x, region.w) } else { (region.y, region.h) };
            let mut free = i32::MIN;
            for k in 0..=n {
                let at = first + k;
                let strong = at % every == 0;
                if (strong || z >= 6) && k < n {
                    let (light, strength) =
                        if strong { (Rgba8::rgb(0, 0xe0, 0xff), 0.6) } else { (Rgba8::BLACK, 0.25) };
                    if vertical {
                        (top..bottom).for_each(|y| self.lay(left + k * z, y, light, strength));
                    } else {
                        (left..right).for_each(|x| self.lay(x, top + k * z, light, strength));
                    }
                }
                // (a number names the pixel that begins at its line, and is written at that pixel's middle)
                if k == n || !strong || at < 0 {
                    continue;
                }
                let (wide, tall) = (text_width(at as u32), 5 * INKED);
                let middle = k * z + z / 2;
                let (x, y, begins, ends) = if vertical {
                    let x = left + middle - wide / 2;
                    (x, top - tall - 4, x, x + wide + 6)
                } else {
                    let y = top + middle - tall / 2;
                    (left - wide - 4, y, y, y + tall + 4)
                };
                if begins >= free {
                    self.number(at as u32, x, y);
                    free = ends;
                }
            }
        }
    }

    /// The edge of `mask`, for the `region` drawn at (`left`, `top`), as a dashed line.
    pub fn selection(&mut self, mask: &Mask, region: IRect, left: u32, top: u32, z: u32) {
        let z = z as i32;
        let picked = |x: i32, y: i32| mask.get(x, y) >= 128;
        for (x, y) in region.iter().filter(|&(x, y)| picked(x, y)) {
            let (x0, y0) = (left as i32 + (x - region.x) * z, top as i32 + (y - region.y) * z);
            for k in 0..z {
                let dash = |at: i32| if at / 3 % 2 == 0 { Rgba8::WHITE } else { Rgba8::BLACK };
                let edges = [
                    (picked(x - 1, y), x0, y0 + k),
                    (picked(x + 1, y), x0 + z - 1, y0 + k),
                    (picked(x, y - 1), x0 + k, y0),
                    (picked(x, y + 1), x0 + k, y0 + z - 1),
                ];
                for (_, px, py) in edges.into_iter().filter(|e| !e.0) {
                    self.lay(px, py, dash(px + py), 1.0);
                }
            }
        }
    }

    pub fn png(&self) -> Result<Vec<u8>> {
        let rgba: Vec<u8> = self.px.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        image_io::encode_png(self.w, self.h, &rgba)
    }
}

/// The mean color of `cell`, see-through pixels counting for nothing but the alpha.
fn average(r: &Raster, cell: IRect) -> Rgba8 {
    let (mut sum, mut alpha) = ([0u64; 3], 0u64);
    for (x, y) in cell.iter() {
        let c = r.get_pixel(x, y);
        alpha += c.a as u64;
        for (s, v) in sum.iter_mut().zip([c.r, c.g, c.b]) {
            *s += v as u64 * c.a as u64;
        }
    }
    if alpha == 0 {
        return Rgba8::TRANSPARENT;
    }
    let [r, g, b] = sum.map(|s| (s / alpha) as u8);
    Rgba8::new(r, g, b, (alpha / cell.area().max(1) as u64) as u8)
}
