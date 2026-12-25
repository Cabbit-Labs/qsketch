//! Brush settings and the stroke engine.
//!
//! Photoshop semantics: **flow** is how much paint each dab deposits, and
//! **opacity** caps how much a single stroke can build up. The engine keeps a
//! per-stroke coverage buffer (`0..=1` per pixel, accumulated with flow) and
//! rewrites affected pixels as `original ⊕ color·(coverage·opacity)`, so
//! overlapping dabs inside one stroke never exceed the opacity cap.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::blend::src_over;
use crate::color::Rgba8;
use crate::geom::{IRect, Pt};
use crate::layer::Layer;
use crate::mask::Mask;
use crate::raster::{tile_rect, Raster, TILE, TILE_PX};
use crate::shape::Spans;

use crate::color::Hsv;
use crate::tip::{Rng, TipImage};

/// Name of the analytic round tip (the default when `tip` is empty).
pub const ROUND_TIP: &str = "Round";
/// Name of the built-in square tip. With anti-aliasing off it is drawn exactly
/// (see [`BrushSettings::is_pixel_square`]) instead of sampled from its image.
pub const SQUARE_TIP: &str = "Square";

/// What drives the dab angle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AngleControl {
    #[default]
    Off,
    /// Follow the stroke direction.
    Direction,
    /// Rotate with pen pressure.
    Pressure,
}

/// How a grain texture combines with the dab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextureMode {
    /// `dab × grain` — grain lightens.
    #[default]
    Multiply,
    /// `dab − (1 − grain)` — grain carves holes, hard contrast.
    Subtract,
    /// Only the darkest paper valleys stay white: `smoothstep` on grain.
    Height,
}

/// Input stabilizer applied on top of exponential `smoothing`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StabilizerMode {
    #[default]
    Off,
    /// "Lazy brush": the stroke is dragged behind the pointer on a rope of
    /// fixed length, so jitter shorter than the rope never reaches the canvas.
    Rope,
    /// Moving average over the last N samples; smooths without lag on release.
    Average,
}

/// `edge_feather` of a plain 1 px anti-aliased rim: what every brush saved
/// before the setting existed was painted with.
pub const LEGACY_EDGE_FEATHER: f32 = 1.0;
/// `edge_feather` of a new brush: a 2.5 px eased rim, enough that the edge no
/// longer reads as stair-stepped without visibly blurring it.
pub const DEFAULT_EDGE_FEATHER: f32 = 2.5;
/// Widest rim the Brush Settings slider offers, in pixels.
pub const MAX_EDGE_FEATHER: f32 = 16.0;

fn legacy_edge_feather() -> f32 {
    LEGACY_EDGE_FEATHER
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrushSettings {
    pub name: String,
    /// Diameter in pixels.
    pub size: f32,
    /// 0 = fully soft, 1 = hard edge (still feathered by `edge_feather` if `antialias`).
    pub hardness: f32,
    /// Width in pixels of the soft rim around a round dab, on top of `hardness`
    /// (1 = a plain anti-aliased edge; wider rims fade the outermost pixels so
    /// the edge reads soft instead of stair-stepped). Only used with
    /// `antialias`, and only by the analytic round tip. Brushes saved before
    /// this existed load as 1, which is exactly how they always painted.
    #[serde(default = "legacy_edge_feather")]
    pub edge_feather: f32,
    /// Stroke opacity cap, 0..=1.
    pub opacity: f32,
    /// Per-dab flow, 0..=1.
    pub flow: f32,
    /// Dab spacing as a fraction of diameter.
    pub spacing: f32,
    pub pressure_size: bool,
    pub pressure_opacity: bool,
    /// Size at zero pressure as a fraction of `size` (when `pressure_size`).
    pub min_size: f32,
    /// Smart pressure taper, 0..=1 (0 = pressure goes through untouched). The
    /// pressure may only change so fast per distance drawn, so a sudden drop
    /// from medium to nothing (a pen flicked off the tablet, a sensor dip)
    /// eases out into a gradual taper instead of a step or a needle. Gradual,
    /// deliberate pressure changes are never touched, and the stroke never
    /// goes past where the pen stopped. Higher = longer, gentler tapers. Works
    /// on the curved pressure.
    pub pressure_taper: f32,
    /// Position smoothing 0..=1 (0 = raw input).
    pub smoothing: f32,
    /// Anti-aliased edges. Off gives Aseprite-style hard pixels (pencil).
    pub antialias: bool,
    pub stabilizer: StabilizerMode,
    /// Stabilizer strength 0..=1 (rope length / averaging window).
    pub stabilizer_strength: f32,
    /// Rope mode: finish the stroke at the pointer when released.
    pub stabilizer_catch_up: bool,

    // --- Brush tip shape ---
    /// Tip image name from the brush library; empty or "Round" = analytic round.
    pub tip: String,
    /// Tip rotation in degrees.
    pub angle: f32,
    /// Vertical squash of the tip, 0.01..=1.
    pub roundness: f32,
    pub flip_x: bool,
    pub flip_y: bool,

    // --- Shape dynamics ---
    pub shape_dynamics: bool,
    /// Random size variation, 0..=1 (fraction of size).
    pub size_jitter: f32,
    /// Random angle variation, 0..=1 (fraction of a full turn).
    pub angle_jitter: f32,
    pub angle_control: AngleControl,
    /// Random roundness variation, 0..=1.
    pub roundness_jitter: f32,
    /// Floor for jittered roundness, 0..=1.
    pub min_roundness: f32,

    // --- Scattering ---
    pub scattering: bool,
    /// Scatter distance as a multiple of the diameter, 0..=5.
    pub scatter: f32,
    /// Dabs per spacing step, 1..=16.
    pub scatter_count: u32,
    /// Scatter along the stroke as well as across it.
    pub scatter_both_axes: bool,
    /// Pressure reduces scatter.
    pub scatter_pressure: bool,

    // --- Texture (paper grain) ---
    pub texture_enabled: bool,
    /// Texture name from the brush library; empty = none.
    pub texture: String,
    /// Texture tile scale, 0.1..=8.
    pub texture_scale: f32,
    /// How strongly the grain shows, 0..=1.
    pub texture_depth: f32,
    pub texture_invert: bool,
    pub texture_mode: TextureMode,
    /// Sample the grain per dab (moves with the brush) instead of in canvas space.
    pub texture_each_tip: bool,

    // --- Transfer ---
    pub transfer: bool,
    /// Random per-dab flow variation, 0..=1.
    pub flow_jitter: f32,

    // --- Color dynamics ---
    pub color_dynamics: bool,
    /// Per-dab blend towards the background color, 0..=1.
    pub fg_bg_jitter: f32,
    /// Pressure controls the foreground/background blend.
    pub fg_bg_pressure: bool,
    /// Hue jitter, 0..=1 (fraction of the hue wheel).
    pub hue_jitter: f32,
    pub sat_jitter: f32,
    pub bri_jitter: f32,

    // --- Noise ---
    /// Add per-pixel noise to soft edges.
    pub noise: bool,

    /// Pixel-perfect freehand (hard round tips only): the L-shaped double
    /// pixels a hand-drawn 1 px line leaves at every turn are dropped, so
    /// the line is a clean 8-connected chain, as in Aseprite.
    pub pixel_perfect: bool,
    /// Ordered-dither ink: each pixel is painted fully or not at all, with a
    /// fixed canvas-aligned pattern deciding which, so softness and opacity
    /// become dither density (pixel-art shading) instead of blending.
    pub dither: crate::filter::DitherPattern,
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self {
            name: "Hard Round".into(),
            size: 23.0,
            hardness: 0.9,
            edge_feather: DEFAULT_EDGE_FEATHER,
            opacity: 1.0,
            flow: 0.7,
            spacing: 0.1,
            pressure_size: true,
            pressure_opacity: false,
            min_size: 0.1,
            pressure_taper: 0.4,
            smoothing: 0.2,
            antialias: true,
            stabilizer: StabilizerMode::Off,
            stabilizer_strength: 0.5,
            stabilizer_catch_up: true,
            tip: String::new(),
            angle: 0.0,
            roundness: 1.0,
            flip_x: false,
            flip_y: false,
            shape_dynamics: false,
            size_jitter: 0.0,
            angle_jitter: 0.0,
            angle_control: AngleControl::Off,
            roundness_jitter: 0.0,
            min_roundness: 0.25,
            scattering: false,
            scatter: 1.0,
            scatter_count: 1,
            scatter_both_axes: false,
            scatter_pressure: false,
            texture_enabled: false,
            texture: String::new(),
            texture_scale: 1.0,
            texture_depth: 0.5,
            texture_invert: false,
            texture_mode: TextureMode::Multiply,
            texture_each_tip: false,
            transfer: false,
            flow_jitter: 0.0,
            color_dynamics: false,
            fg_bg_jitter: 0.0,
            fg_bg_pressure: false,
            hue_jitter: 0.0,
            sat_jitter: 0.0,
            bri_jitter: 0.0,
            noise: false,
            pixel_perfect: false,
            dither: crate::filter::DitherPattern::None,
        }
    }
}

impl BrushSettings {
    pub fn preset(name: &str) -> Self {
        Self::presets().into_iter().find(|p| p.name == name).unwrap_or_default()
    }

    pub fn presets() -> Vec<BrushSettings> {
        let d = BrushSettings::default();
        vec![
            BrushSettings { name: "Hard Round".into(), ..d.clone() },
            BrushSettings { name: "Soft Round".into(), hardness: 0.0, flow: 0.5, spacing: 0.08, ..d.clone() },
            BrushSettings {
                name: "Pencil".into(),
                size: 3.0,
                hardness: 1.0,
                edge_feather: LEGACY_EDGE_FEATHER,
                flow: 1.0,
                spacing: 0.05,
                pressure_size: true,
                pressure_opacity: true,
                min_size: 0.3,
                smoothing: 0.1,
                ..d.clone()
            },
            BrushSettings {
                name: "Ink Pen".into(),
                size: 8.0,
                hardness: 1.0,
                edge_feather: LEGACY_EDGE_FEATHER,
                flow: 1.0,
                spacing: 0.05,
                pressure_size: true,
                min_size: 0.05,
                smoothing: 0.4,
                ..d.clone()
            },
            BrushSettings {
                name: "Airbrush".into(),
                size: 80.0,
                hardness: 0.0,
                flow: 0.08,
                spacing: 0.05,
                pressure_size: false,
                pressure_opacity: true,
                ..d.clone()
            },
            BrushSettings {
                name: "Marker".into(),
                size: 30.0,
                hardness: 0.85,
                opacity: 0.6,
                flow: 1.0,
                spacing: 0.1,
                pressure_size: false,
                ..d.clone()
            },
            BrushSettings {
                name: "Pixel".into(),
                size: 1.0,
                hardness: 1.0,
                edge_feather: LEGACY_EDGE_FEATHER,
                flow: 1.0,
                spacing: 0.1,
                pressure_size: false,
                pressure_opacity: false,
                smoothing: 0.0,
                antialias: false,
                pixel_perfect: true,
                ..d.clone()
            },
            BrushSettings {
                name: "Chalk".into(),
                size: 36.0,
                flow: 0.8,
                spacing: 0.12,
                tip: "Chalk".into(),
                pressure_opacity: true,
                shape_dynamics: true,
                angle_jitter: 1.0,
                texture_enabled: true,
                texture: "Rough Paper".into(),
                texture_depth: 0.6,
                ..d.clone()
            },
            BrushSettings {
                name: "Charcoal".into(),
                size: 28.0,
                flow: 0.6,
                spacing: 0.08,
                tip: "Charcoal".into(),
                angle: 35.0,
                roundness: 0.6,
                pressure_opacity: true,
                shape_dynamics: true,
                angle_control: AngleControl::Direction,
                size_jitter: 0.15,
                texture_enabled: true,
                texture: "Fine Grain".into(),
                texture_depth: 0.35,
                ..d.clone()
            },
            BrushSettings {
                name: "Spatter".into(),
                size: 60.0,
                flow: 0.5,
                spacing: 0.3,
                tip: "Spatter".into(),
                shape_dynamics: true,
                angle_jitter: 1.0,
                size_jitter: 0.4,
                scattering: true,
                scatter: 0.8,
                scatter_count: 2,
                scatter_both_axes: true,
                ..d.clone()
            },
            BrushSettings {
                name: "Scatter Leaves".into(),
                size: 40.0,
                flow: 1.0,
                spacing: 0.9,
                tip: "Leaf".into(),
                shape_dynamics: true,
                angle_jitter: 1.0,
                size_jitter: 0.5,
                scattering: true,
                scatter: 1.5,
                scatter_count: 2,
                scatter_both_axes: true,
                color_dynamics: true,
                fg_bg_jitter: 0.5,
                hue_jitter: 0.06,
                bri_jitter: 0.3,
                ..d.clone()
            },
            BrushSettings {
                name: "Flat Marker".into(),
                size: 40.0,
                opacity: 0.7,
                flow: 1.0,
                spacing: 0.06,
                tip: "Flat Marker".into(),
                angle: 45.0,
                pressure_size: false,
                ..d.clone()
            },
            BrushSettings {
                name: "Dry Bristle".into(),
                size: 48.0,
                flow: 0.55,
                spacing: 0.06,
                tip: "Bristle".into(),
                shape_dynamics: true,
                angle_control: AngleControl::Direction,
                transfer: true,
                flow_jitter: 0.4,
                texture_enabled: true,
                texture: "Canvas".into(),
                texture_depth: 0.4,
                ..d.clone()
            },
            // Wear and weather, for textures: docs/BRUSHES.md says how each is used.
            BrushSettings {
                name: "Rust Bloom".into(),
                size: 48.0,
                flow: 1.0,
                spacing: 0.5,
                tip: "Corroded Patch".into(),
                shape_dynamics: true,
                angle_jitter: 1.0,
                size_jitter: 0.6,
                scattering: true,
                scatter: 0.4,
                scatter_both_axes: true,
                texture_enabled: true,
                texture: "Rust Scale".into(),
                texture_depth: 0.3,
                ..d.clone()
            },
            BrushSettings {
                name: "Flaked Paint".into(),
                size: 90.0,
                flow: 1.0,
                spacing: 0.25,
                tip: "Torn Edge Round".into(),
                pressure_size: false,
                shape_dynamics: true,
                angle_jitter: 1.0,
                texture_enabled: true,
                texture: "Flaked Paint".into(),
                texture_depth: 1.0,
                ..d.clone()
            },
            BrushSettings {
                name: "Paint Chips".into(),
                size: 40.0,
                flow: 1.0,
                spacing: 0.7,
                tip: "Paint Chips".into(),
                shape_dynamics: true,
                angle_jitter: 1.0,
                size_jitter: 0.5,
                scattering: true,
                scatter: 0.5,
                scatter_both_axes: true,
                ..d.clone()
            },
            BrushSettings {
                name: "Grime Wash".into(),
                size: 120.0,
                flow: 0.16,
                spacing: 0.14,
                tip: "Grime Cloud".into(),
                pressure_size: false,
                pressure_opacity: true,
                shape_dynamics: true,
                angle_jitter: 1.0,
                size_jitter: 0.3,
                scattering: true,
                scatter: 0.2,
                scatter_both_axes: true,
                texture_enabled: true,
                texture: "Caked Dust".into(),
                texture_depth: 0.5,
                ..d.clone()
            },
            BrushSettings {
                name: "Rain Streaks".into(),
                size: 70.0,
                hardness: 0.2,
                flow: 0.3,
                spacing: 0.08,
                pressure_size: false,
                pressure_opacity: true,
                texture_enabled: true,
                texture: "Rain Streaks".into(),
                texture_depth: 1.0,
                ..d.clone()
            },
            BrushSettings {
                name: "Stone Grain".into(),
                size: 140.0,
                hardness: 0.3,
                flow: 0.4,
                spacing: 0.1,
                pressure_size: false,
                pressure_opacity: true,
                texture_enabled: true,
                texture: "Weathered Rock".into(),
                texture_depth: 1.0,
                ..d.clone()
            },
            BrushSettings {
                name: "Strata".into(),
                size: 140.0,
                hardness: 0.3,
                flow: 0.4,
                spacing: 0.1,
                pressure_size: false,
                pressure_opacity: true,
                texture_enabled: true,
                texture: "Sandstone Beds".into(),
                texture_depth: 1.0,
                ..d.clone()
            },
            BrushSettings {
                name: "Stone Pits".into(),
                size: 60.0,
                flow: 0.9,
                spacing: 0.7,
                tip: "Stone Pits".into(),
                shape_dynamics: true,
                angle_jitter: 1.0,
                size_jitter: 0.5,
                scattering: true,
                scatter: 0.5,
                scatter_both_axes: true,
                ..d.clone()
            },
            BrushSettings {
                name: "Lichen".into(),
                size: 34.0,
                flow: 1.0,
                spacing: 1.1,
                tip: "Lichen Rosette".into(),
                shape_dynamics: true,
                angle_jitter: 1.0,
                size_jitter: 0.7,
                scattering: true,
                scatter: 1.0,
                scatter_both_axes: true,
                ..d.clone()
            },
        ]
    }

    pub fn clamp(&mut self) {
        self.size = self.size.clamp(1.0, 2000.0);
        self.hardness = self.hardness.clamp(0.0, 1.0);
        self.edge_feather = self.edge_feather.clamp(LEGACY_EDGE_FEATHER, MAX_EDGE_FEATHER);
        self.opacity = self.opacity.clamp(0.0, 1.0);
        self.flow = self.flow.clamp(0.01, 1.0);
        self.spacing = self.spacing.clamp(0.01, 5.0);
        self.min_size = self.min_size.clamp(0.0, 1.0);
        self.pressure_taper = self.pressure_taper.clamp(0.0, 1.0);
        self.smoothing = self.smoothing.clamp(0.0, 1.0);
        self.stabilizer_strength = self.stabilizer_strength.clamp(0.0, 1.0);
        self.angle = self.angle.rem_euclid(360.0);
        self.roundness = self.roundness.clamp(0.01, 1.0);
        self.size_jitter = self.size_jitter.clamp(0.0, 1.0);
        self.angle_jitter = self.angle_jitter.clamp(0.0, 1.0);
        self.roundness_jitter = self.roundness_jitter.clamp(0.0, 1.0);
        self.min_roundness = self.min_roundness.clamp(0.01, 1.0);
        self.scatter = self.scatter.clamp(0.0, 5.0);
        self.scatter_count = self.scatter_count.clamp(1, 16);
        self.texture_scale = self.texture_scale.clamp(0.1, 8.0);
        self.texture_depth = self.texture_depth.clamp(0.0, 1.0);
        self.flow_jitter = self.flow_jitter.clamp(0.0, 1.0);
        self.fg_bg_jitter = self.fg_bg_jitter.clamp(0.0, 1.0);
        self.hue_jitter = self.hue_jitter.clamp(0.0, 1.0);
        self.sat_jitter = self.sat_jitter.clamp(0.0, 1.0);
        self.bri_jitter = self.bri_jitter.clamp(0.0, 1.0);
        if self.tip == ROUND_TIP {
            self.tip.clear();
        }
    }

    /// True when the tip is the analytic round dab.
    pub fn is_round(&self) -> bool {
        self.tip.is_empty() || self.tip == ROUND_TIP
    }

    /// True for the hard-edged square: an N px one marks exactly N × N pixels.
    /// Its image stops short of the tile's edge, so sampling it would not.
    pub fn is_pixel_square(&self) -> bool {
        !self.antialias && self.tip == SQUARE_TIP
    }

    /// Hard round and square tips step along the pixel grid rather than by
    /// spacing, so their lines are thin and even.
    pub fn walks_pixels(&self) -> bool {
        !self.antialias && (self.is_round() || self.is_pixel_square())
    }

    /// Radius of one dab at `pressure`, in document pixels.
    pub fn dab_radius(&self, pressure: f32) -> f32 {
        let scale = if self.pressure_size { self.min_size + (1.0 - self.min_size) * pressure } else { 1.0 };
        (self.size * scale / 2.0).max(0.5)
    }

    /// The pixels one dab at `center` would put ink on, row by row — the same
    /// coverage test `StrokeEngine::dab` rasterizes with, so a cursor preview
    /// outlines exactly what a press will paint. A soft tip still reports the
    /// pixels it reaches; how hard it hits them is the hardness ring's job.
    ///
    /// `None` when there is no such set to show: a sampled tip, or randomized
    /// placement / shape, where the dab lands somewhere this cannot predict.
    /// The pixels a straight stroke from `a` to `b` would put ink on, for a
    /// hard round or square tip: the same grid walk `StrokeEngine::extend` takes, one
    /// dab footprint per step, so a Shift+click preview outlines exactly the
    /// line that will be drawn. `None` when the tip is anti-aliased, soft or
    /// jittered — then there is no crisp pixel set to promise.
    pub fn line_spans(&self, a: Pt, b: Pt, pressure: f32) -> Option<Spans> {
        if !self.walks_pixels() {
            return None;
        }
        let r = self.dab_radius(pressure);
        let p0 = pixel_snap(a, r);
        let p1 = pixel_snap(b, r);
        let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
        let n = dx.abs().max(dy.abs()).round() as i32;
        if n > 4096 {
            return None;
        }
        let mut rows: Vec<(i32, i32)> = Vec::new();
        let mut y0 = i32::MAX;
        for k in 0..=n {
            let t = if n == 0 { 0.0 } else { k as f32 / n as f32 };
            let p = Pt::new(p0.x + (dx * t).round(), p0.y + (dy * t).round());
            let d = self.dab_spans(p, pressure)?;
            // Merge row runs: a disc (or square) swept along a segment covers one
            // contiguous run per row, so min/max per row is exact.
            if rows.is_empty() {
                y0 = d.y0;
                rows = d.rows;
                continue;
            }
            let new_y0 = y0.min(d.y0);
            let new_y1 = (y0 + rows.len() as i32).max(d.y0 + d.rows.len() as i32);
            let mut merged = vec![(0, 0); (new_y1 - new_y0) as usize];
            for (i, run) in rows.iter().enumerate() {
                merged[(y0 + i as i32 - new_y0) as usize] = *run;
            }
            for (i, run) in d.rows.iter().enumerate() {
                if run.1 <= run.0 {
                    continue;
                }
                let m = &mut merged[(d.y0 + i as i32 - new_y0) as usize];
                *m = if m.1 <= m.0 { *run } else { (m.0.min(run.0), m.1.max(run.1)) };
            }
            y0 = new_y0;
            rows = merged;
        }
        (!rows.is_empty()).then_some(Spans { y0, rows })
    }

    pub fn dab_spans(&self, center: Pt, pressure: f32) -> Option<Spans> {
        let cov = self.dab_coverage(center, pressure)?;
        let w = cov.rect.w as usize;
        let rows = cov
            .alpha
            .chunks(w.max(1))
            .map(|row| {
                // A dab is convex, so each row is one run.
                let marked = |a: &f32| *a >= DAB_MIN_ALPHA;
                match (row.iter().position(marked), row.iter().rposition(marked)) {
                    (Some(a), Some(b)) => (cov.rect.x + a as i32, cov.rect.x + b as i32 + 1),
                    _ => (0, 0),
                }
            })
            .collect();
        Some(Spans { y0: cov.rect.y, rows })
    }

    /// How much ink one dab at `center` lays on each pixel: coverage ×
    /// flow × opacity, straight alpha in `0..=1`, row-major over `rect`. The
    /// same falloff `StrokeEngine::dab` rasterizes with, so a cursor can show
    /// the mark (soft rim included) before it is made. `None` in the cases
    /// [`Self::dab_spans`] declines.
    pub fn dab_coverage(&self, center: Pt, pressure: f32) -> Option<DabCoverage> {
        let jittered = self.scattering
            || (self.shape_dynamics
                && (self.size_jitter > 0.0
                    || self.angle_jitter > 0.0
                    || self.roundness_jitter > 0.0
                    || self.angle_control != AngleControl::Off));
        if jittered {
            return None;
        }
        self.dab_coverage_with(PaintMode::Paint, None, center, pressure)
    }

    /// [`Self::dab_coverage`] for any stroke mode and tip image: what a press
    /// of that tool would mark. `tip` is the image the stroke engine would be
    /// given (`None` for the analytic round dab); a brush that names an image
    /// tip but is not handed one has no shape to show. Smudge and Blur always
    /// work with a plain disc of the brush's size and hardness, whatever tip,
    /// angle or roundness it holds, so that is what they report.
    ///
    /// A sampled tip is read the way the rasterizer reads it, hard-edged
    /// unless anti-aliased; the grain texture is left out, and so is the
    /// faint haze of a soft image (see [`TIP_FAINT`]), which is not shape.
    ///
    /// A brush that scatters its dabs or jitters their size, angle or
    /// roundness reports the dab it starts from: the tip at its set size and
    /// angle, at `center`. No single dab will land exactly so, but it is the
    /// shape the brush is made of.
    pub fn dab_coverage_with(
        &self,
        mode: PaintMode,
        tip: Option<&TipImage>,
        center: Pt,
        pressure: f32,
    ) -> Option<DabCoverage> {
        let disc = matches!(mode, PaintMode::Smudge | PaintMode::Blur);
        let square = !disc && self.is_pixel_square();
        let tip = if disc || square || self.is_round() { None } else { Some(tip?) };
        let r = self.dab_radius(pressure);
        // A hard-edged dab lands on whole pixels, though not under Smudge or Blur.
        let center = if self.antialias || disc { center } else { pixel_snap(center, r) };
        let alpha = (if self.pressure_opacity { self.flow * pressure } else { self.flow }) * self.opacity;
        // The user angle is counter-clockwise on screen; raster y points down.
        let (sin, cos) = if disc { (0.0, 1.0) } else { (-self.angle.to_radians()).sin_cos() };
        // Same bounds the rasterizer walks: rotating an r × r·roundness
        // ellipse keeps it inside r, and the anti-aliased rim adds a pixel.
        let reach = dab_reach(r, square, sin, cos);
        let bounds = IRect::from_f32_bounds(center.x - reach, center.y - reach, center.x + reach, center.y + reach);
        if bounds.is_empty() {
            return None;
        }
        let (fx, fy) = if disc {
            (1.0, 1.0)
        } else {
            (if self.flip_x { -1.0 } else { 1.0 }, if self.flip_y { -1.0 } else { 1.0 })
        };
        let inv_round = if disc { 1.0 } else { 1.0 / self.roundness.clamp(0.01, 1.0) };
        let lod = match tip {
            Some(t) if self.antialias => t.lod_for_radius(r),
            _ => 0.0,
        };
        let mut out = Vec::with_capacity((bounds.w * bounds.h) as usize);
        for y in bounds.y..bounds.bottom() {
            let py = y as f32 + 0.5 - center.y;
            for x in bounds.x..bounds.right() {
                let px = x as f32 + 0.5 - center.x;
                let lx = (px * cos + py * sin) * fx;
                let ly = (-px * sin + py * cos) * inv_round * fy;
                let fall = match tip {
                    None if square => square_mark(lx, ly, r),
                    None => falloff((lx * lx + ly * ly).sqrt(), r, self.hardness, self.antialias, self.edge_feather),
                    Some(t) => {
                        let v = t.sample_tip_lod(lx / r, ly / r, lod);
                        if !self.antialias {
                            if v >= 0.5 {
                                1.0
                            } else {
                                0.0
                            }
                        } else if v < TIP_FAINT {
                            0.0
                        } else {
                            v
                        }
                    }
                };
                out.push(fall * alpha);
            }
        }
        Some(DabCoverage { rect: bounds, alpha: out })
    }

    /// How far from the pointer a scattering brush can put ink, in document
    /// pixels: the farthest a dab's center is thrown plus the dab's own
    /// radius. `None` for a brush that does not scatter.
    pub fn scatter_reach(&self) -> Option<f32> {
        if !self.scattering || self.scatter <= 0.0 {
            return None;
        }
        let r = self.dab_radius(1.0);
        // Thrown along the stroke as well as across it, a dab can land on
        // the diagonal of the two.
        let diagonal = if self.scatter_both_axes { std::f32::consts::SQRT_2 } else { 1.0 };
        Some(self.scatter * r * 2.0 * diagonal + r)
    }

    /// Whether any randomized feature is active (the preview needs a stable seed).
    pub fn is_randomized(&self) -> bool {
        (self.shape_dynamics && (self.size_jitter > 0.0 || self.angle_jitter > 0.0 || self.roundness_jitter > 0.0))
            || self.scattering
            || (self.transfer && self.flow_jitter > 0.0)
            || (self.color_dynamics
                && (self.fg_bg_jitter > 0.0 || self.hue_jitter > 0.0 || self.sat_jitter > 0.0 || self.bri_jitter > 0.0))
            || self.noise
    }
}

/// A pixel counts as marked by a dab once its ink survives rounding to 8-bit
/// alpha: the rim of a soft tip fades below it well before the falloff
/// reaches zero.
pub const DAB_MIN_ALPHA: f32 = 0.5 / 255.0;

/// Below this a sampled tip is haze, not shape: a cursor outline that
/// followed every faint speck of a soft image would wrap the whole square.
pub const TIP_FAINT: f32 = 0.04;

/// What one dab lays down, per pixel (see [`BrushSettings::dab_coverage`]).
#[derive(Clone, Debug, PartialEq)]
pub struct DabCoverage {
    pub rect: IRect,
    /// Row-major over `rect`, `0..=1`.
    pub alpha: Vec<f32>,
}

impl DabCoverage {
    /// Half of the strongest ink in the dab: where a soft or anti-aliased
    /// dab reads as ending. The faint rim beyond it is reached but hardly
    /// marked, and an outline that took it in would look a size too big.
    pub fn half_strength(&self) -> f32 {
        self.alpha.iter().copied().fold(0.0, f32::max) * 0.5
    }

    /// The pixel-boundary segments (document space) around the marked pixels,
    /// every run of edges in one segment. Unlike [`Spans`] this follows any
    /// shape: a tip with holes, several islands, a notch in one row.
    ///
    /// A pixel is marked from `level` up. [`DAB_MIN_ALPHA`] takes every pixel
    /// the dab reaches; [`Self::half_strength`] is the edge a soft dab is
    /// seen to have.
    pub fn outline(&self, level: f32) -> Vec<[Pt; 2]> {
        let (w, h) = (self.rect.w.max(0) as usize, self.rect.h.max(0) as usize);
        if w == 0 || h == 0 || self.alpha.len() < w * h {
            return Vec::new();
        }
        let level = level.max(DAB_MIN_ALPHA);
        let on = |x: usize, y: usize| self.alpha[y * w + x] >= level;
        let (ox, oy) = (self.rect.x as f32, self.rect.y as f32);
        let mut out = Vec::new();
        // Edges between row y-1 and row y, for each line y = 0..=h.
        for y in 0..=h {
            let mut start = None;
            for x in 0..=w {
                let edge = x < w && (y > 0 && on(x, y - 1)) != (y < h && on(x, y));
                match (edge, start) {
                    (true, None) => start = Some(x),
                    (false, Some(x0)) => {
                        out.push([Pt::new(ox + x0 as f32, oy + y as f32), Pt::new(ox + x as f32, oy + y as f32)]);
                        start = None;
                    }
                    _ => {}
                }
            }
        }
        // Edges between column x-1 and column x, for each line x = 0..=w.
        for x in 0..=w {
            let mut start = None;
            for y in 0..=h {
                let edge = y < h && (x > 0 && on(x - 1, y)) != (x < w && on(x, y));
                match (edge, start) {
                    (true, None) => start = Some(y),
                    (false, Some(y0)) => {
                        out.push([Pt::new(ox + x as f32, oy + y0 as f32), Pt::new(ox + x as f32, oy + y as f32)]);
                        start = None;
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaintMode {
    Paint,
    Erase,
    /// Clone stamp: each pixel takes its color from a source raster at a
    /// fixed offset (see [`StrokeEngine::with_clone_source`]); the brush
    /// shape, flow and opacity apply as for paint.
    Clone,
    /// Smudge: the dab picks up what is under it and drags it along; the
    /// brush's opacity is the strength (1 = never fades, never picks up).
    Smudge,
    /// Blur (SAI's blur tool): softens what is under the brush in place;
    /// opacity is the strength, the brush size sets how far it blends.
    Blur,
    /// Shading ink: every pixel under the brush whose color is in the ramp
    /// (see [`StrokeEngine::with_shading`]) steps one slot along it; other
    /// pixels are left alone. Each pixel steps once per stroke.
    Shade,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeSample {
    pub pos: Pt,
    /// 0..=1 (1.0 for mouse).
    pub pressure: f32,
}

/// Per-dab geometry after dynamics are applied.
#[derive(Clone, Copy, Debug)]
struct DabShape {
    radius: f32,
    /// Rotation in radians.
    angle: f32,
    roundness: f32,
}

pub struct StrokeEngine {
    settings: BrushSettings,
    mode: PaintMode,
    color: Rgba8,
    /// Background color for `fg_bg_jitter`.
    bg: Rgba8,
    tip: Option<Arc<TipImage>>,
    texture: Option<Arc<TipImage>>,
    alpha_lock: bool,
    original: Raster,
    selection: Option<Arc<Mask>>,
    coverage: HashMap<usize, Box<[f32; TILE_PX]>>,
    /// Per-pixel accumulated dab color (color dynamics, or clone stamp where
    /// the alpha carries the source's transparency).
    colors: Option<HashMap<usize, Box<[[f32; 4]; TILE_PX]>>>,
    /// Clone source: the raster to sample and the offset added to each
    /// destination pixel to find its source pixel.
    clone: Option<(Arc<Raster>, i32, i32)>,
    /// Smudge pickup: colors under the previous dab, stored relative to that
    /// dab's center (side `smudge_side`), so moving the dab drags them along.
    smudge: Option<(Vec<[f32; 4]>, Pt)>,
    smudge_side: i32,
    /// Shading ramp and step direction (+1 / -1).
    shade: Option<(Vec<Rgba8>, i32)>,
    /// Pixel-perfect: the last chain point stamped and the one still
    /// waiting to see whether the next point makes it an L-corner.
    pp_prev: Option<Pt>,
    pp_pending: Option<(Pt, f32)>,
    last: Option<StrokeSample>,
    /// The latest pressure the device actually reported (before tapering).
    taper_target: Option<f32>,
    smooth_pos: Option<Pt>,
    /// The last raw (unsmoothed) input position, so the stroke can finish
    /// exactly where the pointer stopped.
    last_raw: Option<Pt>,
    /// Smoothing length in document pixels (0 = raw input). The filter is a
    /// function of distance moved, not of sample count, so the lag behind the
    /// pointer is bounded by a few pixels however fast the hand moves or
    /// however often the device reports.
    smooth_len: f32,
    /// Stroke direction in radians from the last two positions.
    direction: f32,
    /// Distance to travel before the next dab.
    until_next_dab: f32,
    dabs: usize,
    dirty_total: IRect,
    /// Dabs placed but not yet written into the raster (see `flush`).
    pending: IRect,
    rng: Rng,
}

/// Smoothing length in screen pixels for a slider value 0..=1: 0.2 → ~2 px,
/// 0.4 → ~8 px, 1 → 44 px.
fn smoothing_len(smoothing: f32) -> f32 {
    let s = smoothing.clamp(0.0, 1.0);
    s * s * 40.0 + s * 4.0
}

impl StrokeEngine {
    /// Begin a stroke on `layer`. When erasing on an alpha-locked layer, pass
    /// the background color as `color` (Photoshop behaviour).
    pub fn new(
        mut settings: BrushSettings,
        mode: PaintMode,
        color: Rgba8,
        layer: &Layer,
        selection: Option<Arc<Mask>>,
    ) -> Self {
        settings.clamp();
        let colors = if (settings.color_dynamics && mode == PaintMode::Paint) || mode == PaintMode::Clone {
            Some(HashMap::new())
        } else {
            None
        };
        let smudge_side = (settings.size.ceil() as i32 + 4).max(3);
        let smooth_len = smoothing_len(settings.smoothing);
        Self {
            settings,
            mode,
            color,
            bg: Rgba8::WHITE,
            tip: None,
            texture: None,
            alpha_lock: layer.props.alpha_locked,
            original: layer.raster.clone(),
            selection,
            coverage: HashMap::new(),
            colors,
            clone: None,
            smudge: None,
            smudge_side,
            shade: None,
            pp_prev: None,
            pp_pending: None,
            last: None,
            taper_target: None,
            smooth_pos: None,
            last_raw: None,
            smooth_len,
            direction: 0.0,
            until_next_dab: 0.0,
            dabs: 0,
            dirty_total: IRect::EMPTY,
            pending: IRect::EMPTY,
            rng: Rng::new(0x5EED),
        }
    }

    /// Scale the smoothing length to the view: the slider is tuned in screen
    /// pixels, so a zoomed-in canvas smooths over fewer document pixels.
    /// Clone stamp source: pixels are read from `src` at `(x + dx, y + dy)`.
    pub fn with_clone_source(mut self, src: Arc<Raster>, dx: i32, dy: i32) -> Self {
        self.clone = Some((src, dx, dy));
        self
    }

    /// Shading ink: pixels whose color is in `ramp` move `dir` slots along
    /// it (clamped at the ends). Only meaningful with [`PaintMode::Shade`].
    pub fn with_shading(mut self, ramp: Vec<Rgba8>, dir: i32) -> Self {
        self.shade = Some((ramp, if dir < 0 { -1 } else { 1 }));
        self
    }

    fn pixel_perfect(&self) -> bool {
        self.settings.pixel_perfect && self.settings.walks_pixels()
    }

    /// Pixel-perfect chain step: stamp the pending point unless `p` shows it
    /// to be the corner of an L (orthogonal step in, orthogonal step out,
    /// ending diagonal to where it began), in which case it is dropped.
    fn chain_point(&mut self, raster: &mut Raster, p: Pt, pressure: f32) -> IRect {
        let mut dirty = IRect::EMPTY;
        if let Some((b, bp)) = self.pp_pending {
            let is_l = self.pp_prev.is_some_and(|a| {
                let (dx1, dy1) = ((b.x - a.x).abs(), (b.y - a.y).abs());
                let (dx2, dy2) = ((p.x - b.x).abs(), (p.y - b.y).abs());
                let (dx, dy) = ((p.x - a.x).abs(), (p.y - a.y).abs());
                let ortho = |dx: f32, dy: f32| (dx == 1.0 && dy == 0.0) || (dx == 0.0 && dy == 1.0);
                ortho(dx1, dy1) && ortho(dx2, dy2) && dx == 1.0 && dy == 1.0
            });
            if !is_l {
                dirty = self.dab_group(raster, b, bp);
                self.pp_prev = Some(b);
            }
        }
        self.pp_pending = Some((p, pressure));
        dirty
    }

    pub fn with_zoom(mut self, zoom: f32) -> Self {
        self.smooth_len = smoothing_len(self.settings.smoothing) / zoom.max(0.01);
        self
    }

    /// Use a tip image instead of the analytic round dab.
    pub fn with_tip(mut self, tip: Option<Arc<TipImage>>) -> Self {
        self.tip = tip;
        self
    }

    /// Grain texture (only used when `texture_enabled`).
    pub fn with_texture(mut self, texture: Option<Arc<TipImage>>) -> Self {
        self.texture = texture;
        self
    }

    /// Background color for foreground/background color jitter.
    pub fn with_background(mut self, bg: Rgba8) -> Self {
        self.bg = bg;
        self
    }

    /// Seed for the per-stroke random source (previews want determinism).
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.rng = Rng::new(seed);
        self
    }

    pub fn settings(&self) -> &BrushSettings {
        &self.settings
    }

    pub fn dirty_total(&self) -> IRect {
        self.dirty_total
    }

    pub fn dab_count(&self) -> usize {
        self.dabs
    }

    fn radius_for(&self, pressure: f32) -> f32 {
        self.settings.dab_radius(pressure)
    }

    fn alpha_for(&self, pressure: f32) -> f32 {
        let s = &self.settings;
        if s.pressure_opacity {
            s.flow * pressure
        } else {
            s.flow
        }
    }

    /// Feed a new input sample. Returns the pixel rect modified by this call.
    pub fn extend(&mut self, raster: &mut Raster, sample: StrokeSample) -> IRect {
        let r = self.extend_deferred(raster, sample);
        self.flush(raster);
        r
    }

    /// Place the dabs for `sample` without writing them into `raster` yet:
    /// several samples in a row then cost one pass over the pixels they
    /// cover (in `flush`) instead of one pass per dab. The returned rect is
    /// what `flush` will change. Smudge dabs read what is under them and
    /// are always written at once.
    pub fn extend_deferred(&mut self, raster: &mut Raster, sample: StrokeSample) -> IRect {
        let reported = sample.pressure.clamp(0.0, 1.0);
        self.taper_target = Some(reported);
        self.last_raw = Some(sample.pos);
        // Distance-based low-pass on position: the painted point closes the
        // gap to the pointer by a fraction that grows with the distance moved
        // (1 - e^(-d / len)), so a big jump is followed almost fully and only
        // small jitter is damped. A per-sample blend would instead cut the
        // corners of fast turns by an amount that depends on the mouse's
        // report rate.
        let pos = match self.smooth_pos {
            Some(sp) if self.smooth_len > 0.0 => {
                let d = sp.dist(sample.pos);
                let k = 1.0 - (-d / self.smooth_len).exp();
                sp.lerp(sample.pos, k)
            }
            _ => sample.pos,
        };
        self.smooth_pos = Some(pos);
        let pressure = self.tapered(reported, pos);
        let cur = StrokeSample { pos, pressure };

        let Some(last) = self.last else {
            let r = self.dab_group(raster, pos, pressure);
            if self.pixel_perfect() {
                self.pp_prev = Some(pixel_snap(pos, self.radius_for(pressure)));
            }
            self.last = Some(cur);
            self.until_next_dab = self.spacing_px(pressure);
            return r;
        };

        let mut dirty = IRect::EMPTY;
        let dist = last.pos.dist(pos);
        if dist <= 0.0 {
            self.last = Some(cur);
            return dirty;
        }
        self.direction = (pos.y - last.pos.y).atan2(pos.x - last.pos.x);
        // A hard round or square tip walks the pixel grid one step at a time, so a
        // diagonal is a thin 8-connected line rather than a staircase of
        // doubled corners; sub-pixel spacing would only re-stamp the same
        // pixels.
        if self.settings.walks_pixels() {
            let p0 = pixel_snap(last.pos, self.radius_for(last.pressure));
            let p1 = pixel_snap(pos, self.radius_for(pressure));
            let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
            let n = dx.abs().max(dy.abs()).round() as i32;
            let pp = self.pixel_perfect();
            for k in 1..=n {
                let t = k as f32 / n as f32;
                let p = Pt::new(p0.x + (dx * t).round(), p0.y + (dy * t).round());
                let pr = last.pressure + (pressure - last.pressure) * t;
                let r = if pp { self.chain_point(raster, p, pr) } else { self.dab_group(raster, p, pr) };
                dirty = dirty.union(&r);
            }
            self.last = Some(cur);
            return dirty;
        }
        let mut travelled = self.until_next_dab;
        while travelled <= dist {
            let t = travelled / dist;
            let p = last.pos.lerp(pos, t);
            let pr = last.pressure + (pressure - last.pressure) * t;
            dirty = dirty.union(&self.dab_group(raster, p, pr));
            travelled += self.spacing_px(pr);
        }
        self.until_next_dab = travelled - dist;
        self.last = Some(cur);
        dirty
    }

    /// Finish the stroke. Guarantees at least one dab (a click) was placed,
    /// and lands the smoothed path on the pointer's final position.
    pub fn finish(&mut self, raster: &mut Raster) -> IRect {
        let mut catch_up = IRect::EMPTY;
        if let (Some(raw), Some(sp), Some(last)) = (self.last_raw, self.smooth_pos, self.last) {
            if self.smooth_len > 0.0 && sp.dist(raw) > 0.25 {
                self.smooth_len = 0.0;
                let reported = self.taper_target.unwrap_or(last.pressure);
                catch_up = self.extend(raster, StrokeSample { pos: raw, pressure: reported });
            }
        }
        if let Some((b, bp)) = self.pp_pending.take() {
            let r = self.dab_group(raster, b, bp);
            catch_up = if catch_up.is_empty() { r } else { catch_up.union(&r) };
        }
        let r = if self.dabs == 0 {
            if let Some(l) = self.last {
                self.dab_group(raster, l.pos, l.pressure)
            } else {
                IRect::EMPTY
            }
        } else {
            IRect::EMPTY
        };
        self.flush(raster);
        if self.mode == PaintMode::Erase {
            raster.prune_empty_tiles();
        }
        if r.is_empty() {
            catch_up
        } else if catch_up.is_empty() {
            r
        } else {
            r.union(&catch_up)
        }
    }

    /// Write the dabs placed since the last flush into `raster`; returns the
    /// rect that changed.
    pub fn flush(&mut self, raster: &mut Raster) -> IRect {
        let r = std::mem::replace(&mut self.pending, IRect::EMPTY);
        if !r.is_empty() {
            self.apply(raster, r);
        }
        r
    }

    /// Distance (document pixels) over which pressure may swing across its
    /// whole range, or `None` when tapering is off. About a quarter of a brush
    /// width at the lowest setting and five widths at the highest.
    fn taper_len(&self) -> Option<f32> {
        let t = self.settings.pressure_taper;
        if t <= 0.0 {
            return None;
        }
        Some(((0.25 + 4.75 * t) * self.settings.size).max(2.0))
    }

    /// The pressure to paint with for a device reading of `target` at `pos`:
    /// the reading, unless it moved faster than the taper allows over the
    /// distance since the last sample (falls may run at the allowed rate,
    /// rises twice as fast so a stroke can swell quickly).
    fn tapered(&self, target: f32, pos: Pt) -> f32 {
        let (Some(len), Some(last)) = (self.taper_len(), self.last) else { return target };
        let step = last.pos.dist(pos) / len;
        target.clamp(last.pressure - step, last.pressure + 2.0 * step)
    }

    /// The pressure the last sample was painted with, after tapering.
    pub fn painted_pressure(&self) -> Option<f32> {
        self.last.map(|l| l.pressure)
    }

    fn spacing_px(&self, pressure: f32) -> f32 {
        (self.settings.spacing * self.radius_for(pressure) * 2.0).max(0.25)
    }

    /// Resolve jitter/dynamics into a concrete dab shape.
    fn shape_for(&mut self, pressure: f32) -> DabShape {
        let s = &self.settings;
        let mut radius = self.radius_for(pressure);
        // The user angle is counter-clockwise on screen (Photoshop's dial); the
        // raster's y axis points down, so negate it. `direction` is already in
        // raster space and is added as-is.
        let mut angle = -s.angle.to_radians();
        let mut roundness = s.roundness;
        if s.shape_dynamics {
            if s.size_jitter > 0.0 {
                radius *= (1.0 - s.size_jitter * self.rng.unit()).max(0.02);
            }
            match s.angle_control {
                AngleControl::Off => {}
                AngleControl::Direction => angle += self.direction,
                AngleControl::Pressure => angle += pressure * std::f32::consts::TAU,
            }
            if s.angle_jitter > 0.0 {
                angle += self.rng.signed() * s.angle_jitter * std::f32::consts::PI;
            }
            if s.roundness_jitter > 0.0 {
                let r = roundness * (1.0 - s.roundness_jitter * self.rng.unit());
                roundness = r.max(s.min_roundness.min(roundness));
            }
        }
        DabShape { radius: radius.max(0.5), angle, roundness: roundness.clamp(0.01, 1.0) }
    }

    /// Per-dab flow after Transfer jitter.
    fn flow_for(&mut self, pressure: f32) -> f32 {
        let mut a = self.alpha_for(pressure);
        if self.settings.transfer && self.settings.flow_jitter > 0.0 {
            a *= 1.0 - self.settings.flow_jitter * self.rng.unit();
        }
        a
    }

    /// Per-dab color after Color Dynamics.
    fn color_for(&mut self, pressure: f32) -> [f32; 4] {
        let s = &self.settings;
        let fg = self.color.to_f32();
        if !s.color_dynamics || self.mode == PaintMode::Erase {
            return fg;
        }
        let bg = self.bg.to_f32();
        let mut c = fg;
        if s.fg_bg_jitter > 0.0 || s.fg_bg_pressure {
            let mut t = if s.fg_bg_pressure { 1.0 - pressure } else { 0.0 };
            if s.fg_bg_jitter > 0.0 {
                t = (t + s.fg_bg_jitter * self.rng.unit()).min(1.0);
            }
            for i in 0..3 {
                c[i] = fg[i] + (bg[i] - fg[i]) * t;
            }
        }
        if s.hue_jitter > 0.0 || s.sat_jitter > 0.0 || s.bri_jitter > 0.0 {
            let mut hsv = Hsv::from_rgb(c[0], c[1], c[2]);
            if s.hue_jitter > 0.0 {
                hsv.h = (hsv.h + self.rng.signed() * s.hue_jitter * 180.0).rem_euclid(360.0);
            }
            if s.sat_jitter > 0.0 {
                hsv.s = (hsv.s + self.rng.signed() * s.sat_jitter).clamp(0.0, 1.0);
            }
            if s.bri_jitter > 0.0 {
                hsv.v = (hsv.v + self.rng.signed() * s.bri_jitter).clamp(0.0, 1.0);
            }
            let [r, g, b] = hsv.to_rgb();
            c[0] = r;
            c[1] = g;
            c[2] = b;
        }
        c
    }

    /// One spacing step: a single dab, or a scattered cluster.
    fn dab_group(&mut self, raster: &mut Raster, center: Pt, pressure: f32) -> IRect {
        let s = &self.settings;
        if !s.scattering || (s.scatter <= 0.0 && s.scatter_count <= 1) {
            return self.dab(raster, center, pressure);
        }
        let count = s.scatter_count.max(1);
        let both = s.scatter_both_axes;
        let mut amount = s.scatter * self.radius_for(pressure) * 2.0;
        if s.scatter_pressure {
            amount *= 1.0 - pressure * 0.9;
        }
        let (dx, dy) = (self.direction.cos(), self.direction.sin());
        let mut dirty = IRect::EMPTY;
        for _ in 0..count {
            let across = self.rng.signed() * amount;
            let along = if both { self.rng.signed() * amount } else { 0.0 };
            // Perpendicular = (-dy, dx).
            let p = Pt::new(center.x - dy * across + dx * along, center.y + dx * across + dy * along);
            dirty = dirty.union(&self.dab(raster, p, pressure));
        }
        dirty
    }

    /// Smudge: drop the pickup buffer onto the dab, then refill it from what
    /// is now there. Round tip, hardness honored; custom tips are not.
    fn smudge_dab(&mut self, raster: &mut Raster, center: Pt, pressure: f32) -> IRect {
        let r = self.radius_for(pressure).max(0.5);
        let strength = self.settings.opacity.clamp(0.0, 1.0) * self.alpha_for(pressure).clamp(0.0, 1.0);
        let side = self.smudge_side;
        let half = side / 2;
        // Buffer cell (bx, by) holds the pixel at center + (bx - half, by - half).
        let cx = center.x.floor() as i32;
        let cy = center.y.floor() as i32;
        let rect = IRect::new(cx - half, cy - half, side, side).intersect(&raster.rect());
        if rect.is_empty() {
            return IRect::EMPTY;
        }
        let hardness = self.settings.hardness;
        let feather = self.settings.edge_feather;
        let aa = self.settings.antialias;
        let sel = self.selection.clone();
        let alpha_lock = self.alpha_lock;
        let read = |raster: &Raster, x: i32, y: i32| raster.get_pixel(x, y).to_f32();
        if let Some((buf, _prev)) = self.smudge.take() {
            // Deposit what we carry at the same offset from the new center.
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    let (px, py) = (x as f32 + 0.5 - center.x, y as f32 + 0.5 - center.y);
                    let mut f = falloff((px * px + py * py).sqrt(), r, hardness, aa, feather) * strength;
                    if f <= 0.0 {
                        continue;
                    }
                    if let Some(m) = &sel {
                        f *= m.coverage(x, y);
                    }
                    let bx = x - cx + half;
                    let by = y - cy + half;
                    if bx < 0 || by < 0 || bx >= side || by >= side {
                        continue;
                    }
                    let src = buf[(by * side + bx) as usize];
                    let dst = read(raster, x, y);
                    let mut out = [0.0; 4];
                    for k in 0..4 {
                        out[k] = dst[k] + (src[k] - dst[k]) * f;
                    }
                    if alpha_lock {
                        out[3] = dst[3];
                    }
                    raster.set_pixel(x, y, Rgba8::from_f32(out));
                }
            }
            // Pick up: keep most of what we carry, take some of what is here.
            let keep = strength;
            let mut nb = vec![[0.0f32; 4]; (side * side) as usize];
            for by in 0..side {
                for bx in 0..side {
                    let (x, y) = (cx - half + bx, cy - half + by);
                    let here = read(raster, x, y);
                    let old = buf[(by * side + bx) as usize];
                    let mut v = [0.0; 4];
                    for k in 0..4 {
                        v[k] = here[k] + (old[k] - here[k]) * keep;
                    }
                    nb[(by * side + bx) as usize] = v;
                }
            }
            self.smudge = Some((nb, center));
        } else {
            let mut nb = vec![[0.0f32; 4]; (side * side) as usize];
            for by in 0..side {
                for bx in 0..side {
                    nb[(by * side + bx) as usize] = read(raster, cx - half + bx, cy - half + by);
                }
            }
            self.smudge = Some((nb, center));
        }
        self.dirty_total = self.dirty_total.union(&rect);
        rect
    }

    /// Blur: mix each pixel under the dab toward a box blur of its
    /// surroundings (premultiplied, so soft edges don't darken).
    fn blur_dab(&mut self, raster: &mut Raster, center: Pt, pressure: f32) -> IRect {
        let r = self.radius_for(pressure).max(0.5);
        let strength = self.settings.opacity.clamp(0.0, 1.0) * self.alpha_for(pressure).clamp(0.0, 1.0) * 0.6;
        if strength <= 0.0 {
            return IRect::EMPTY;
        }
        let k = ((r * 0.18).round() as i32).clamp(1, 12);
        let rect =
            IRect::from_f32_bounds(center.x - r - 1.0, center.y - r - 1.0, center.x + r + 1.0, center.y + r + 1.0)
                .intersect(&raster.rect());
        if rect.is_empty() {
            return IRect::EMPTY;
        }
        // premultiplied snapshot of the dab area plus a k-pixel margin
        let src = rect.expand(k).intersect(&raster.rect());
        let (sw, sh) = (src.w as usize, src.h as usize);
        let mut a = vec![[0.0f32; 4]; sw * sh];
        for y in 0..sh {
            for x in 0..sw {
                let c = raster.get_pixel(src.x + x as i32, src.y + y as i32).to_f32();
                a[y * sw + x] = [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]];
            }
        }
        // separable box blur (edge pixels average over what exists)
        let mut b = vec![[0.0f32; 4]; sw * sh];
        for y in 0..sh {
            for x in 0..sw {
                let (x0, x1) = (x.saturating_sub(k as usize), (x + k as usize).min(sw - 1));
                let mut acc = [0.0f32; 4];
                for xx in x0..=x1 {
                    for c in 0..4 {
                        acc[c] += a[y * sw + xx][c];
                    }
                }
                let n = (x1 - x0 + 1) as f32;
                b[y * sw + x] = [acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n];
            }
        }
        let hardness = self.settings.hardness;
        let feather = self.settings.edge_feather;
        let aa = self.settings.antialias;
        let sel = self.selection.clone();
        let alpha_lock = self.alpha_lock;
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                let (px, py) = (x as f32 + 0.5 - center.x, y as f32 + 0.5 - center.y);
                let mut f = falloff((px * px + py * py).sqrt(), r, hardness, aa, feather) * strength;
                if let Some(m) = &sel {
                    f *= m.coverage(x, y);
                }
                if f <= 0.0 {
                    continue;
                }
                let (sx, sy) = ((x - src.x) as usize, (y - src.y) as usize);
                let (y0, y1) = (sy.saturating_sub(k as usize), (sy + k as usize).min(sh - 1));
                let mut acc = [0.0f32; 4];
                for yy in y0..=y1 {
                    for c in 0..4 {
                        acc[c] += b[yy * sw + sx][c];
                    }
                }
                let n = (y1 - y0 + 1) as f32;
                let bl = [acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n];
                let cur = a[sy * sw + sx];
                let mut pm = [0.0f32; 4];
                for c in 0..4 {
                    pm[c] = cur[c] + (bl[c] - cur[c]) * f;
                }
                let alpha = if alpha_lock { cur[3] } else { pm[3] };
                let out = if pm[3] > 1e-6 {
                    [pm[0] / pm[3], pm[1] / pm[3], pm[2] / pm[3], alpha]
                } else {
                    [0.0, 0.0, 0.0, if alpha_lock { cur[3] } else { 0.0 }]
                };
                raster.set_pixel(x, y, Rgba8::from_f32(out));
            }
        }
        self.dirty_total = self.dirty_total.union(&rect);
        rect
    }

    fn dab(&mut self, raster: &mut Raster, center: Pt, pressure: f32) -> IRect {
        self.dabs += 1;
        if self.mode == PaintMode::Smudge {
            return self.smudge_dab(raster, center, pressure);
        }
        if self.mode == PaintMode::Blur {
            return self.blur_dab(raster, center, pressure);
        }
        let shape = self.shape_for(pressure);
        let alpha = self.flow_for(pressure);
        if alpha <= 0.0 {
            return IRect::EMPTY;
        }
        let dab_color = self.color_for(pressure);
        let r = shape.radius;
        // A hard-edged dab lands on whole pixels, image tips too: stamped at
        // the pointer's sub-pixel position, the same tip would threshold to a
        // slightly different shape with every dab.
        let center = if !self.settings.antialias { pixel_snap(center, r) } else { center };
        let square = self.settings.is_pixel_square();
        let (sin, cos) = shape.angle.sin_cos();
        // Bounding radius: rotation of an r × r·roundness ellipse stays within r.
        let reach = dab_reach(r, square, sin, cos);
        let rect = IRect::from_f32_bounds(center.x - reach, center.y - reach, center.x + reach, center.y + reach)
            .intersect(&raster.rect());
        if rect.is_empty() {
            return IRect::EMPTY;
        }
        let s = &self.settings;
        let hardness = s.hardness;
        let feather = s.edge_feather;
        let aa = s.antialias;
        let fx = if s.flip_x { -1.0 } else { 1.0 };
        let fy = if s.flip_y { -1.0 } else { 1.0 };
        let inv_round = 1.0 / shape.roundness;
        let tip = if s.is_round() || square { None } else { self.tip.clone() };
        // A small dab reads a prefiltered copy of a big tip, so its grain
        // averages out instead of aliasing; hard-edged dabs keep the crisp one.
        let tip_lod = match &tip {
            Some(t) if aa => t.lod_for_radius(r),
            _ => 0.0,
        };
        let texture = if s.texture_enabled { self.texture.clone() } else { None };
        let tex_scale = s.texture_scale;
        let tex_depth = s.texture_depth;
        let tex_invert = s.texture_invert;
        let tex_mode = s.texture_mode;
        let tex_each_tip = s.texture_each_tip;
        let noise = s.noise;
        let noise_seed = self.rng.next_u64();
        let use_colors = self.colors.is_some();
        let clone = self.clone.clone();
        let dab_seed = self.dabs as u64;
        // Each 64 px tile's coverage is independent of the others, so large
        // dabs fill their tiles in parallel; small ones stay on this thread.
        let tiles_x = raster.tiles_x();
        let list = raster.tiles_in_rect(rect);
        for &(tx, ty) in &list {
            let idx = raster.tile_index(tx, ty);
            self.coverage.entry(idx).or_insert_with(|| Box::new([0.0; TILE_PX]));
            if let Some(m) = self.colors.as_mut() {
                m.entry(idx).or_insert_with(|| Box::new([[0.0; 4]; TILE_PX]));
            }
        }
        let mut wanted = vec![false; raster.tile_count()];
        for &(tx, ty) in &list {
            wanted[raster.tile_index(tx, ty)] = true;
        }
        let mut covs: Vec<(usize, &mut Box<[f32; TILE_PX]>)> =
            self.coverage.iter_mut().filter(|(k, _)| wanted[**k]).map(|(k, v)| (*k, v)).collect();
        covs.sort_unstable_by_key(|(k, _)| *k);
        let cols: Vec<Option<&mut Box<[[f32; 4]; TILE_PX]>>> = match self.colors.as_mut() {
            Some(m) => {
                let mut v: Vec<(usize, &mut Box<[[f32; 4]; TILE_PX]>)> =
                    m.iter_mut().filter(|(k, _)| wanted[**k]).map(|(k, v)| (*k, v)).collect();
                v.sort_unstable_by_key(|(k, _)| *k);
                v.into_iter().map(|(_, b)| Some(b)).collect()
            }
            None => (0..covs.len()).map(|_| None).collect(),
        };
        let fill_tile = |(idx, cov, mut col): TileJob<'_>| {
            let (tx, ty) = (idx as u32 % tiles_x, idx as u32 / tiles_x);
            let tr = tile_rect(tx, ty);
            let sub = rect.intersect(&tr);
            for y in sub.y..sub.bottom() {
                let py = y as f32 + 0.5 - center.y;
                for x in sub.x..sub.right() {
                    let px = x as f32 + 0.5 - center.x;
                    // Into tip space: un-rotate, un-squash.
                    let lx = (px * cos + py * sin) * fx;
                    let ly = (-px * sin + py * cos) * inv_round * fy;
                    let mut fall = match &tip {
                        None if square => square_mark(lx, ly, r),
                        None => {
                            let dist = (lx * lx + ly * ly).sqrt();
                            falloff(dist, r, hardness, aa, feather)
                        }
                        Some(t) => {
                            let v = t.sample_tip_lod(lx / r, ly / r, tip_lod);
                            if aa {
                                v
                            } else if v >= 0.5 {
                                1.0
                            } else {
                                0.0
                            }
                        }
                    };
                    if fall <= 0.0 {
                        continue;
                    }
                    if let Some(tex) = &texture {
                        let (u, v) = if tex_each_tip {
                            ((lx + r) / tex_scale, (ly + r) / tex_scale)
                        } else {
                            (x as f32 / tex_scale, y as f32 / tex_scale)
                        };
                        let mut g = tex.sample_wrap(u, v);
                        if tex_invert {
                            g = 1.0 - g;
                        }
                        fall = match tex_mode {
                            TextureMode::Multiply => fall * (1.0 - tex_depth * (1.0 - g)),
                            TextureMode::Subtract => (fall - tex_depth * (1.0 - g)).max(0.0),
                            TextureMode::Height => {
                                let t = ((g - (1.0 - tex_depth)) / tex_depth.max(0.01)).clamp(0.0, 1.0);
                                fall * t * t * (3.0 - 2.0 * t)
                            }
                        };
                        if fall <= 0.0 {
                            continue;
                        }
                    }
                    if noise && fall < 0.999 {
                        let h = hash_pixel(x, y, noise_seed ^ dab_seed);
                        fall *= 1.0 - (1.0 - fall) * h;
                    }
                    let li = (y - tr.y) as usize * TILE + (x - tr.x) as usize;
                    let c = &mut cov[li];
                    let add = alpha * fall * (1.0 - *c);
                    if add <= 0.0 {
                        continue;
                    }
                    // The clone stamp's color is whatever sits under the
                    // source point; its alpha travels with it.
                    let dab_color = match &clone {
                        Some((src, dx, dy)) => src.get_pixel(x + dx, y + dy).to_f32(),
                        None => dab_color,
                    };
                    if use_colors {
                        if let Some(col) = col.as_deref_mut() {
                            let total = *c + add;
                            let w = add / total;
                            let pc = &mut col[li];
                            for i in 0..4 {
                                pc[i] += (dab_color[i] - pc[i]) * w;
                            }
                        }
                    }
                    *c += add;
                }
            }
        };
        let jobs: Vec<_> = covs.into_iter().zip(cols).map(|((k, c), col)| (k, c, col)).collect();
        // Threads only pay off for big dabs (about 128 × 128 px and up).
        if rect.w as i64 * rect.h as i64 >= PARALLEL_MIN_PX {
            use rayon::prelude::*;
            jobs.into_par_iter().for_each(fill_tile);
        } else {
            jobs.into_iter().for_each(fill_tile);
        }
        self.pending = self.pending.union(&rect);
        self.dirty_total = self.dirty_total.union(&rect);
        rect
    }

    /// Recompute `rect` pixels of `raster` from the original + coverage.
    fn apply(&self, raster: &mut Raster, rect: IRect) {
        let opacity = self.settings.opacity;
        let dither = self.settings.dither;
        let base_color = self.color.to_f32();
        let tiles_x = raster.tiles_x();
        let tiles: Vec<(u32, u32)> = raster
            .tiles_in_rect(rect)
            .into_iter()
            .filter(|&(tx, ty)| self.coverage.contains_key(&((ty * tiles_x + tx) as usize)))
            .collect();
        let apply_tile = |tx: u32, ty: u32, dst: &mut crate::raster::Tile| {
            let idx = (ty * tiles_x + tx) as usize;
            let Some(cov) = self.coverage.get(&idx) else { return };

            let colors = self.colors.as_ref().and_then(|m| m.get(&idx));
            let tr = tile_rect(tx, ty);
            let sub = rect.intersect(&tr);
            let orig = self.original.tile(tx, ty).cloned();
            let sel = self.selection.clone();
            for y in sub.y..sub.bottom() {
                for x in sub.x..sub.right() {
                    let li = (y - tr.y) as usize * TILE + (x - tr.x) as usize;
                    let c = cov[li];
                    if c <= 0.0 {
                        continue;
                    }
                    let mut eff = c * opacity;
                    if let Some(m) = &sel {
                        eff *= m.coverage(x, y);
                        if eff <= 0.0 {
                            continue;
                        }
                    }
                    if dither != crate::filter::DitherPattern::None && self.mode != PaintMode::Smudge {
                        // All or nothing: the pattern decides which pixels a
                        // partial amount reaches.
                        if eff < crate::filter::fx::dither_threshold(x, y, dither) {
                            continue;
                        }
                        eff = 1.0;
                    }
                    let color = match colors {
                        Some(cm) => {
                            let pc = cm[li];
                            let a = if self.mode == PaintMode::Clone { pc[3] } else { base_color[3] };
                            [pc[0], pc[1], pc[2], a]
                        }
                        None => base_color,
                    };
                    let o = match &orig {
                        Some(t) => t.get(li % TILE, li / TILE),
                        None => Rgba8::TRANSPARENT,
                    };
                    let of = o.to_f32();
                    let out = match self.mode {
                        PaintMode::Paint | PaintMode::Clone if self.alpha_lock => {
                            if o.a == 0 {
                                continue;
                            }
                            let k = eff * color[3];
                            [
                                of[0] + (color[0] - of[0]) * k,
                                of[1] + (color[1] - of[1]) * k,
                                of[2] + (color[2] - of[2]) * k,
                                of[3],
                            ]
                        }
                        PaintMode::Paint | PaintMode::Clone => {
                            src_over(of, [color[0], color[1], color[2], color[3] * eff])
                        }
                        PaintMode::Smudge | PaintMode::Blur => continue,
                        PaintMode::Shade => {
                            let Some((ramp, dir)) = &self.shade else { continue };
                            if o.a == 0 || eff < 0.5 {
                                continue;
                            }
                            let Some(i) = ramp.iter().position(|c| c.r == o.r && c.g == o.g && c.b == o.b) else {
                                continue;
                            };
                            let j = (i as i32 + dir).clamp(0, ramp.len() as i32 - 1) as usize;
                            let n = ramp[j];
                            [n.r as f32 / 255.0, n.g as f32 / 255.0, n.b as f32 / 255.0, of[3]]
                        }
                        PaintMode::Erase if self.alpha_lock => {
                            if o.a == 0 {
                                continue;
                            }
                            [
                                of[0] + (color[0] - of[0]) * eff,
                                of[1] + (color[1] - of[1]) * eff,
                                of[2] + (color[2] - of[2]) * eff,
                                of[3],
                            ]
                        }
                        PaintMode::Erase => [of[0], of[1], of[2], of[3] * (1.0 - eff)],
                    };
                    dst.set(li % TILE, li / TILE, Rgba8::from_f32(out));
                }
            }
        };
        if rect.w as i64 * rect.h as i64 >= PARALLEL_MIN_PX {
            raster.par_tiles_mut(&tiles, apply_tile);
        } else {
            for (tx, ty) in tiles {
                apply_tile(tx, ty, raster.tile_mut(tx, ty));
            }
        }
    }
}

/// Cheap per-pixel hash in `0..1` for edge noise.
#[inline]
fn hash_pixel(x: i32, y: i32, seed: u64) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ seed;
    h ^= h >> 31;
    h = h.wrapping_mul(0x7FB5_D329_728E_A185);
    h ^= h >> 27;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// One tile's share of a dab: its index, coverage, and (with color
/// dynamics or the clone stamp) per-pixel colors.
type TileJob<'a> = (usize, &'a mut Box<[f32; TILE_PX]>, Option<&'a mut Box<[[f32; 4]; TILE_PX]>>);

/// Dab rects at least this many pixels are filled and applied on several
/// threads (tile by tile); smaller ones stay on the calling thread, where the
/// hand-off would cost more than it saves.
const PARALLEL_MIN_PX: i64 = 128 * 128;

/// Where a hard-edged dab of radius `r` actually lands: on the pixel grid.
/// An odd diameter centers on the pixel under the pointer, an even one on the
/// corner between pixels, so a 1 px pencil always fills exactly the pixel it
/// is over (at a corner nothing is within 0.5 of the pointer otherwise) and a
/// 2 px one fills a 2×2 square rather than a plus.
#[inline]
pub fn pixel_snap(center: Pt, r: f32) -> Pt {
    let odd = (2.0 * r).round() as i64 % 2 == 1;
    let snap = |v: f32| if odd { v.floor() + 0.5 } else { v.round() };
    Pt::new(snap(center.x), snap(center.y))
}

/// Half the width of the pixels a dab of radius `r` can touch, rim included.
/// Only the square's corners stick out past `r`, by how far it is turned.
#[inline]
fn dab_reach(r: f32, square: bool, sin: f32, cos: f32) -> f32 {
    r * if square { sin.abs() + cos.abs() } else { 1.0 } + 1.0
}

/// The hard square tip of half-width `r`: whether tip-space point `(lx, ly)`
/// is in it, as full or no coverage.
#[inline]
fn square_mark(lx: f32, ly: f32, r: f32) -> f32 {
    if lx.abs().max(ly.abs()) < r {
        1.0
    } else {
        0.0
    }
}

/// Dab intensity at `dist` from the center for radius `r`.
///
/// The rim is `feather` px wide and ends at the dab's outer edge (`r + 0.5`),
/// so softening it eats into the dab rather than growing it. A 1 px rim is
/// plain coverage anti-aliasing, the linear ramp every brush used to have;
/// wider rims ease in and out so they read as soft rather than as a blurred
/// step. A rim is never wider than the radius (floor 1 px), or tiny brushes
/// would never reach full strength at their center.
#[inline]
fn falloff(dist: f32, r: f32, hardness: f32, antialias: bool, feather: f32) -> f32 {
    if !antialias {
        return if dist <= r { 1.0 } else { 0.0 };
    }
    let width = feather.min(r).max(1.0);
    let t = ((r - dist + 0.5) / width).clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    // Ease in over the first extra pixel of width so the slider has no jump
    // at 1 px, where the ramp is exactly the old linear one.
    let eased = t * t * (3.0 - 2.0 * t);
    let edge = t + (eased - t) * (width - 1.0).min(1.0);
    if hardness >= 0.999 {
        return edge;
    }
    let d = dist / r;
    let soft = if d <= hardness {
        1.0
    } else {
        let t = ((d - hardness) / (1.0 - hardness)).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        1.0 - s
    };
    edge * soft
}

/// Render a sample stroke (an S-curve with a pressure ramp) of `settings` into
/// a `w × h` straight-alpha RGBA8 image, for previews and thumbnails. The
/// brush is scaled so the stroke fits, and randomness is seeded for stability.
pub fn render_preview(
    settings: &BrushSettings,
    tip: Option<Arc<TipImage>>,
    texture: Option<Arc<TipImage>>,
    fg: Rgba8,
    bg: Rgba8,
    w: u32,
    h: u32,
) -> Vec<u8> {
    let mut s = settings.clone();
    s.clamp();
    let max_size = (h as f32 * 0.5).max(2.0);
    if s.size > max_size {
        let k = max_size / s.size;
        s.size = max_size;
        // Keep tile-space grain proportional so the preview reads like the canvas.
        s.texture_scale = (s.texture_scale * k).max(0.1);
        // The rim shrinks with the brush so the edge keeps its proportions.
        s.edge_feather = (s.edge_feather * k).max(LEGACY_EDGE_FEATHER);
    }
    s.smoothing = 0.0;
    let layer = Layer::new(1, "preview", w, h);
    let mut raster = layer.raster.clone();
    let mut e = StrokeEngine::new(s, PaintMode::Paint, fg, &layer, None)
        .with_tip(tip)
        .with_texture(texture)
        .with_background(bg)
        .with_seed(7);
    let steps = (w * 2).max(32);
    let margin = w as f32 * 0.08;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = margin + t * (w as f32 - margin * 2.0);
        let y = h as f32 * 0.5 + (t * std::f32::consts::TAU).sin() * h as f32 * 0.22;
        // Pressure ramps 0.1 → 1 → 0.1 like a natural stroke.
        let p = 0.1 + 0.9 * (1.0 - (t * 2.0 - 1.0).abs());
        e.extend(&mut raster, StrokeSample { pos: Pt::new(x, y), pressure: p });
    }
    e.finish(&mut raster);
    raster.to_rgba()
}

/// Apply a pressure curve exponent: `gamma < 1` makes light touches stronger.
pub fn pressure_curve(p: f32, gamma: f32) -> f32 {
    p.clamp(0.0, 1.0).powf(gamma.clamp(0.1, 10.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer() -> Layer {
        Layer::new(1, "L", 128, 128)
    }

    fn taper_brush(taper: f32) -> BrushSettings {
        BrushSettings {
            size: 20.0,
            hardness: 1.0,
            flow: 1.0,
            spacing: 0.05,
            pressure_size: true,
            min_size: 0.0,
            pressure_taper: taper,
            smoothing: 0.0,
            ..Default::default()
        }
    }

    /// Paint a stroke through `(x, y, pressure)` samples; returns the raster
    /// and the pressure each sample was painted with.
    fn taper_stroke(taper: f32, samples: &[(f32, f32, f32)]) -> (Raster, Vec<f32>) {
        let l = layer();
        let mut raster = l.raster.clone();
        let mut e = StrokeEngine::new(taper_brush(taper), PaintMode::Paint, Rgba8::BLACK, &l, None);
        let mut painted = Vec::new();
        for &(x, y, pressure) in samples {
            e.extend(&mut raster, StrokeSample { pos: Pt::new(x, y), pressure });
            painted.push(e.painted_pressure().unwrap());
        }
        e.finish(&mut raster);
        (raster, painted)
    }

    /// Ink height of column `x` (rows with any alpha).
    fn ink_height(r: &Raster, x: i32) -> usize {
        (0..128).filter(|&y| r.get_pixel(x, y).a > 0).count()
    }

    /// Steady strokes along y = 64 with a sudden fall at the end.
    fn flick_off() -> Vec<(f32, f32, f32)> {
        let mut v: Vec<_> = (2..=12).map(|i| (i as f32 * 5.0, 64.0, 0.8)).collect();
        v.push((65.0, 64.0, 0.02));
        v
    }

    #[test]
    fn taper_turns_a_sudden_pressure_drop_into_a_gradual_one() {
        let (_, raw) = taper_stroke(0.0, &flick_off());
        assert!((raw.last().unwrap() - 0.02).abs() < 1e-6, "off = the reading goes straight through");
        let (_, soft) = taper_stroke(0.4, &flick_off());
        // 5 px of travel at this brush size lets the pressure fall by about
        // 5 / 43, not by 0.78.
        let last = *soft.last().unwrap();
        assert!(last > 0.65 && last < 0.8, "{last}");
        // Every step is gentle: nothing falls faster than the limit.
        for w in soft.windows(2) {
            assert!(w[0] - w[1] < 0.13, "{w:?}");
        }
    }

    #[test]
    fn a_taper_never_goes_past_where_the_pen_stopped() {
        // Cut off by a drop while moving, and a pen that stood still while
        // the pressure eased away: the ink stops at the last position (plus
        // the widest radius of the stroke) either way.
        let mut stood_still: Vec<_> = (2..=12).map(|i| (i as f32 * 5.0, 64.0, 0.8)).collect();
        stood_still.extend([(60.0, 64.0, 0.5), (60.0, 64.0, 0.2), (60.3, 64.0, 0.02)]);
        for (samples, stop) in [(flick_off(), 65.0), (stood_still, 60.3)] {
            for taper in [0.0, 0.4, 1.0] {
                let (r, _) = taper_stroke(taper, &samples);
                // A dab at the stop is at most as wide as the steady stretch.
                let reach = stop + 20.0 * 0.8 / 2.0 + 1.5;
                let furthest = (0..128).rev().find(|&x| ink_height(&r, x) > 0).unwrap();
                assert!(furthest as f32 <= reach, "taper {taper}: ink reaches {furthest}, stop {stop}, limit {reach}");
            }
        }
        // And the cut-off is no needle: the end keeps a width in between
        // (a rounded cap) instead of a hair.
        let (blunt, _) = taper_stroke(0.0, &flick_off());
        let (eased, _) = taper_stroke(0.4, &flick_off());
        assert!(ink_height(&eased, 68) > ink_height(&blunt, 68) + 6);
    }

    #[test]
    fn gentle_and_constant_pressure_are_left_alone() {
        let ramp: Vec<_> = (0..=20).map(|i| (10.0 + i as f32 * 5.0, 64.0, 0.2 + 0.04 * i as f32)).collect();
        let steady: Vec<_> = (0..=20).map(|i| (10.0 + i as f32 * 5.0, 64.0, 1.0)).collect();
        for samples in [ramp, steady] {
            let (off, _) = taper_stroke(0.0, &samples);
            let (on, _) = taper_stroke(0.4, &samples);
            assert_eq!(off.to_rgba(), on.to_rgba());
        }
    }

    #[test]
    fn click_paints_a_dot() {
        let l = layer();
        let mut raster = l.raster.clone();
        let s = BrushSettings { size: 10.0, flow: 1.0, pressure_size: false, ..Default::default() };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        e.extend(&mut raster, StrokeSample { pos: Pt::new(50.0, 50.0), pressure: 1.0 });
        e.finish(&mut raster);
        assert_eq!(raster.get_pixel(50, 50), Rgba8::BLACK);
        assert_eq!(raster.get_pixel(50, 60), Rgba8::TRANSPARENT);
        assert!(!e.dirty_total().is_empty());
    }

    /// Smoothing must not skip the tip of a sharp, fast turn, and the stroke
    /// has to end where the pointer stopped.
    #[test]
    fn smoothing_keeps_sharp_corners_and_stroke_end() {
        let l = layer();
        let mut raster = l.raster.clone();
        let s = BrushSettings {
            size: 6.0,
            flow: 1.0,
            hardness: 1.0,
            // A plain 1 px rim, so a pixel under the pointer is covered in full.
            edge_feather: LEGACY_EDGE_FEATHER,
            pressure_size: false,
            smoothing: 0.5,
            ..Default::default()
        };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        // Three samples far apart: a V with its tip at (50, 10).
        for p in [Pt::new(10.0, 60.0), Pt::new(50.0, 10.0), Pt::new(90.0, 60.0)] {
            e.extend(&mut raster, StrokeSample { pos: p, pressure: 1.0 });
        }
        e.finish(&mut raster);
        assert_eq!(raster.get_pixel(50, 10), Rgba8::BLACK, "corner tip skipped");
        assert_eq!(raster.get_pixel(90, 60), Rgba8::BLACK, "stroke end not reached");
    }

    /// The pencil cursor preview has to name the same pixels the press paints,
    /// at whatever sub-pixel position the pointer sits.
    #[test]
    fn dab_spans_match_what_a_click_paints() {
        // size, anti-aliasing, hardness, opacity, edge feather — the knobs that
        // decide which pixels a press actually marks.
        let cases = [
            (1.0, false, 1.0, 1.0, 1.0),
            (3.0, false, 1.0, 1.0, 2.0),
            (4.0, false, 1.0, 1.0, 1.0),
            (7.0, false, 1.0, 1.0, 6.0),
            (6.0, true, 1.0, 1.0, 1.0),
            (6.0, true, 1.0, 1.0, 2.0),
            (9.0, true, 0.5, 1.0, 1.0),
            (9.0, true, 0.5, 1.0, 4.0),
            (12.0, true, 0.2, 1.0, 2.0),
            (11.0, true, 0.9, 0.3, 2.0),
            (11.0, true, 1.0, 1.0, 8.0),
            (3.0, true, 1.0, 1.0, 12.0),
            (5.0, true, 1.0, 0.02, 3.0),
        ];
        for (size, aa, hardness, opacity, feather) in cases {
            for (ox, oy) in [(0.0, 0.0), (0.5, 0.5), (0.3, 0.8)] {
                let l = layer();
                let mut raster = l.raster.clone();
                let s = BrushSettings {
                    size,
                    flow: 1.0,
                    opacity,
                    hardness,
                    edge_feather: feather,
                    antialias: aa,
                    pressure_size: false,
                    smoothing: 0.0,
                    ..Default::default()
                };
                let at = Pt::new(50.0 + ox, 50.0 + oy);
                let spans = s.dab_spans(at, 1.0).expect("round hard tip previews");
                let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
                e.extend(&mut raster, StrokeSample { pos: at, pressure: 1.0 });
                e.finish(&mut raster);
                let case = format!("size {size} aa {aa} hard {hardness} op {opacity} feather {feather} at {ox},{oy}");
                for y in 40..60 {
                    for x in 40..60 {
                        let (a, b) = spans.row(y);
                        let previewed = b > a && x >= a && x < b;
                        let painted = raster.get_pixel(x, y).a > 0;
                        assert_eq!(previewed, painted, "{case}: pixel {x},{y}");
                    }
                }
            }
        }
    }

    /// A 1 px pencil over the corner between four pixels still paints one
    /// pixel (the one under the pointer), and the preview names the same one.
    #[test]
    fn pixel_pencil_never_misses() {
        for (ox, oy) in [(0.0, 0.0), (0.999, 0.001), (0.5, 0.0), (0.25, 0.75)] {
            let l = layer();
            let mut raster = l.raster.clone();
            let s = BrushSettings { size: 1.0, antialias: false, pressure_size: false, ..Default::default() };
            let at = Pt::new(50.0 + ox, 50.0 + oy);
            let spans = s.dab_spans(at, 1.0).unwrap();
            assert_eq!(spans.bounds(), IRect::new(50, 50, 1, 1), "preview at {ox},{oy}");
            let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
            e.extend(&mut raster, StrokeSample { pos: at, pressure: 1.0 });
            e.finish(&mut raster);
            assert_eq!(raster.bounds(), Some(IRect::new(50, 50, 1, 1)), "paint at {ox},{oy}");
        }
        // Even sizes land on the corner: a 2 px pencil is a 2×2 square.
        let s = BrushSettings { size: 2.0, antialias: false, pressure_size: false, ..Default::default() };
        assert_eq!(s.dab_spans(Pt::new(50.3, 50.7), 1.0).unwrap().bounds(), IRect::new(49, 50, 2, 2));
    }

    /// A hard square tip N px wide marks exactly N × N pixels wherever the
    /// pointer is inside a pixel, and the cursor's preview names the same ones.
    #[test]
    fn pixel_square_is_exactly_its_size() {
        let l = layer();
        for size in 1..=17u32 {
            for (ox, oy) in [(0.0, 0.0), (0.999, 0.001), (0.5, 0.49), (0.25, 0.75)] {
                let mut s =
                    BrushSettings { size: size as f32, tip: SQUARE_TIP.into(), ..BrushSettings::preset("Pixel") };
                s.clamp();
                let at = Pt::new(50.0 + ox, 50.0 + oy);
                let spans = s.dab_spans(at, 1.0).unwrap();
                let b = spans.bounds();
                assert_eq!((b.w, b.h), (size as i32, size as i32), "preview of {size} at {ox},{oy}");
                let mut raster = l.raster.clone();
                let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
                e.extend(&mut raster, StrokeSample { pos: at, pressure: 1.0 });
                e.finish(&mut raster);
                assert_eq!(raster.bounds(), Some(b), "paint of {size} at {ox},{oy}");
                for y in b.y..b.bottom() {
                    for x in b.x..b.right() {
                        assert_eq!(raster.get_pixel(x, y).a, 255, "{size}: hole at {x},{y}");
                    }
                }
            }
        }
        // Turned 45°, its corners are not cut off.
        let s = BrushSettings { size: 20.0, angle: 45.0, tip: SQUARE_TIP.into(), ..BrushSettings::preset("Pixel") };
        assert!(s.dab_spans(Pt::new(50.0, 50.0), 1.0).unwrap().bounds().w >= 27);
    }

    /// A hard 1 px stroke along a diagonal is a thin line: one pixel per
    /// row, no doubled corners.
    #[test]
    fn pixel_pencil_draws_thin_diagonals() {
        let l = layer();
        let mut raster = l.raster.clone();
        let s =
            BrushSettings { size: 1.0, antialias: false, pressure_size: false, smoothing: 0.0, ..Default::default() };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        e.extend(&mut raster, StrokeSample { pos: Pt::new(10.2, 10.2), pressure: 1.0 });
        e.extend(&mut raster, StrokeSample { pos: Pt::new(19.7, 19.7), pressure: 1.0 });
        e.finish(&mut raster);
        let mut count = 0;
        for y in 0..40 {
            let row: Vec<i32> = (0..40).filter(|&x| raster.get_pixel(x, y).a > 0).collect();
            if (10..=19).contains(&y) {
                assert_eq!(row, vec![y], "row {y}");
            } else {
                assert!(row.is_empty(), "row {y}");
            }
            count += row.len();
        }
        assert_eq!(count, 10);
    }

    /// Nothing predictable to outline: a sampled tip, scattered dabs.
    #[test]
    fn line_spans_match_a_hard_pencil_stroke() {
        // A 1 px hard pencil from (2,2) to (8,5): the preview must cover
        // exactly the pixels the engine walks, no more, no fewer.
        for size in [1.0, 3.0, 4.0] {
            let b = BrushSettings {
                size,
                flow: 1.0,
                opacity: 1.0,
                hardness: 1.0,
                antialias: false,
                pressure_size: false,
                smoothing: 0.0,
                ..Default::default()
            };
            let (a, z) = (Pt::new(42.5, 42.5), Pt::new(58.5, 49.5));
            let spans = b.line_spans(a, z, 1.0).expect("hard round tip previews");
            let l = layer();
            let mut raster = l.raster.clone();
            let mut eng = StrokeEngine::new(b, PaintMode::Paint, Rgba8::BLACK, &l, None);
            eng.extend(&mut raster, StrokeSample { pos: a, pressure: 1.0 });
            eng.extend(&mut raster, StrokeSample { pos: z, pressure: 1.0 });
            eng.finish(&mut raster);
            for y in 30..70 {
                for x in 30..70 {
                    let (l, r) = spans.row(y);
                    let previewed = x >= l && x < r;
                    let painted = raster.get_pixel(x, y).a > 0;
                    assert_eq!(previewed, painted, "size {size}: pixel ({x},{y})");
                }
            }
        }
    }

    #[test]
    fn dab_coverage_fades_a_soft_tip_and_matches_the_spans() {
        let mut s = BrushSettings { size: 9.0, hardness: 0.2, antialias: true, ..BrushSettings::default() };
        s.opacity = 1.0;
        s.flow = 1.0;
        let at = Pt::new(20.0, 20.0);
        let cov = s.dab_coverage(at, 1.0).unwrap();
        let get = |x: i32, y: i32| cov.alpha[((y - cov.rect.y) * cov.rect.w + (x - cov.rect.x)) as usize];
        assert!(get(19, 19) > get(16, 19), "the middle is denser than the rim");
        assert!(get(19, 19) > 0.5);
        let spans = s.dab_spans(at, 1.0).unwrap();
        assert_eq!(spans.y0, cov.rect.y);
        for (i, &(a, b)) in spans.rows.iter().enumerate() {
            let y = cov.rect.y + i as i32;
            for x in cov.rect.x..cov.rect.right() {
                assert_eq!(x >= a && x < b, get(x, y) >= DAB_MIN_ALPHA, "({x}, {y})");
            }
        }
    }

    #[test]
    fn dab_spans_declines_fuzzy_dabs() {
        let tipped = BrushSettings { tip: "Chalk".into(), ..Default::default() };
        assert!(tipped.dab_spans(Pt::new(10.0, 10.0), 1.0).is_none());
        let scattered = BrushSettings { scattering: true, scatter: 2.0, ..Default::default() };
        assert!(scattered.dab_spans(Pt::new(10.0, 10.0), 1.0).is_none());
    }

    /// A tip that covers only its left half and its top rows, so a wrong
    /// flip, angle or squash puts the preview somewhere else.
    fn corner_tip() -> Arc<TipImage> {
        let mut alpha = vec![0.0; 16 * 16];
        for y in 0..6 {
            for x in 0..16 {
                alpha[y * 16 + x] = 1.0;
            }
        }
        for y in 6..16 {
            for x in 0..4 {
                alpha[y * 16 + x] = 1.0;
            }
        }
        Arc::new(TipImage::from_alpha("corner", 16, 16, alpha))
    }

    /// The footprint of an image tip is the set of pixels the engine paints,
    /// whatever the tip's angle, squash and flips.
    #[test]
    fn image_tip_footprint_is_what_the_engine_paints() {
        let tip = corner_tip();
        for (angle, roundness, flip_x, flip_y) in
            [(0.0, 1.0, false, false), (90.0, 1.0, false, false), (30.0, 0.5, true, false), (200.0, 0.7, false, true)]
        {
            for (ox, oy) in [(0.0, 0.0), (0.37, 0.81)] {
                let l = layer();
                let mut raster = l.raster.clone();
                let s = BrushSettings {
                    size: 31.0,
                    flow: 1.0,
                    opacity: 1.0,
                    antialias: false,
                    pressure_size: false,
                    smoothing: 0.0,
                    tip: "corner".into(),
                    angle,
                    roundness,
                    flip_x,
                    flip_y,
                    ..Default::default()
                };
                let at = Pt::new(64.0 + ox, 64.0 + oy);
                let cov =
                    s.dab_coverage_with(PaintMode::Paint, Some(&tip), at, 1.0).expect("a tip with an image previews");
                let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None).with_tip(Some(tip.clone()));
                e.extend(&mut raster, StrokeSample { pos: at, pressure: 1.0 });
                e.finish(&mut raster);
                let case = format!("angle {angle} roundness {roundness} flip {flip_x},{flip_y} at {ox},{oy}");
                let marked = |x: i32, y: i32| {
                    cov.rect.contains(x, y)
                        && cov.alpha[((y - cov.rect.y) * cov.rect.w + (x - cov.rect.x)) as usize] > 0.0
                };
                let mut any = false;
                for y in 40..90 {
                    for x in 40..90 {
                        let painted = raster.get_pixel(x, y).a > 0;
                        any |= painted;
                        assert_eq!(marked(x, y), painted, "{case}: pixel {x},{y}");
                    }
                }
                assert!(any, "{case}: nothing painted");
            }
        }
    }

    #[test]
    fn a_sampled_tip_without_its_image_has_no_footprint() {
        let s = BrushSettings { tip: "corner".into(), ..Default::default() };
        assert!(s.dab_coverage_with(PaintMode::Paint, None, Pt::new(20.0, 20.0), 1.0).is_none());
        // A scattering brush still shows the dab it is made of.
        let scattered = BrushSettings { scattering: true, scatter: 2.0, tip: "corner".into(), ..Default::default() };
        let plain = BrushSettings { tip: "corner".into(), ..Default::default() };
        let at = Pt::new(20.0, 20.0);
        let cov = scattered.dab_coverage_with(PaintMode::Paint, Some(&corner_tip()), at, 1.0);
        assert!(cov.is_some());
        assert_eq!(cov, plain.dab_coverage_with(PaintMode::Paint, Some(&corner_tip()), at, 1.0));
    }

    /// The half-strength outline of a soft dab sits inside its reach, and a
    /// hard dab has just the one edge.
    #[test]
    fn half_strength_outline_is_the_visible_edge() {
        let extent = |segs: &[[Pt; 2]]| {
            let xs = segs.iter().flat_map(|s| [s[0].x, s[1].x]);
            xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min)
        };
        let at = Pt::new(40.0, 40.0);
        let soft = BrushSettings { size: 24.0, hardness: 0.0, antialias: true, ..Default::default() };
        let cov = soft.dab_coverage(at, 1.0).unwrap();
        let (reach, seen) = (extent(&cov.outline(DAB_MIN_ALPHA)), extent(&cov.outline(cov.half_strength())));
        assert!(seen < reach - 6.0, "seen {seen} reach {reach}");
        assert!((seen - 12.0).abs() <= 2.0, "a hardness-0 dab is at half strength half way out: {seen}");
        let hard = BrushSettings { size: 7.0, antialias: false, ..Default::default() };
        let cov = hard.dab_coverage(at, 1.0).unwrap();
        assert_eq!(cov.outline(DAB_MIN_ALPHA), cov.outline(cov.half_strength()));
    }

    /// Smudge and Blur stamp a plain disc: the tip, angle and squash are not
    /// theirs, and the center is not snapped to the pixel grid.
    #[test]
    fn smudge_and_blur_footprints_are_plain_discs() {
        let s = BrushSettings {
            size: 20.0,
            antialias: false,
            tip: "corner".into(),
            roundness: 0.4,
            angle: 70.0,
            ..Default::default()
        };
        let at = Pt::new(30.3, 30.8);
        for mode in [PaintMode::Smudge, PaintMode::Blur] {
            let cov = s.dab_coverage_with(mode, Some(&corner_tip()), at, 1.0).unwrap();
            for y in 15..46 {
                for x in 15..46 {
                    let (dx, dy) = (x as f32 + 0.5 - at.x, y as f32 + 0.5 - at.y);
                    let inside = (dx * dx + dy * dy).sqrt() <= 10.0;
                    let marked = cov.rect.contains(x, y)
                        && cov.alpha[((y - cov.rect.y) * cov.rect.w + (x - cov.rect.x)) as usize] > 0.0;
                    assert_eq!(marked, inside, "{mode:?} pixel {x},{y}");
                }
            }
        }
    }

    /// Every scattered dab stays inside the reach the cursor rings.
    #[test]
    fn scattered_ink_stays_within_the_reach() {
        let l = Layer::new(1, "l", 400, 400);
        let mut raster = l.raster.clone();
        let s = BrushSettings {
            size: 20.0,
            pressure_size: false,
            scattering: true,
            scatter: 1.5,
            scatter_count: 4,
            scatter_both_axes: true,
            ..Default::default()
        };
        assert!(BrushSettings::default().scatter_reach().is_none());
        let reach = s.scatter_reach().unwrap();
        assert!((reach - (30.0 * std::f32::consts::SQRT_2 + 10.0)).abs() < 1e-3);
        let at = Pt::new(200.0, 200.0);
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        for _ in 0..40 {
            e.extend(&mut raster, StrokeSample { pos: at, pressure: 1.0 });
        }
        e.finish(&mut raster);
        let mut far: f32 = 0.0;
        for y in 0..400 {
            for x in 0..400 {
                if raster.get_pixel(x, y).a > 0 {
                    far = far.max(((x as f32 + 0.5 - at.x).powi(2) + (y as f32 + 0.5 - at.y).powi(2)).sqrt());
                }
            }
        }
        assert!(far > 12.0, "the dabs were thrown: {far}");
        assert!(far <= reach + 1.5, "ink at {far}, reach {reach}");
    }

    /// A hard-edged dab is one fixed set of pixels: moving the pointer within
    /// or across pixels moves the shape whole and never reshapes it.
    #[test]
    fn a_hard_dab_keeps_its_shape_wherever_the_pointer_is() {
        let shape_at = |s: &BrushSettings, at: Pt| -> Vec<(i32, i32)> {
            let cov = s.dab_coverage_with(PaintMode::Paint, None, at, 1.0).unwrap();
            let mut px: Vec<(i32, i32)> = (0..cov.alpha.len() as i32)
                .filter(|&i| cov.alpha[i as usize] > 0.0)
                .map(|i| (cov.rect.x + i % cov.rect.w, cov.rect.y + i / cov.rect.w))
                .collect();
            let (mx, my) = (px.iter().map(|p| p.0).min().unwrap(), px.iter().map(|p| p.1).min().unwrap());
            px.iter_mut().for_each(|p| *p = (p.0 - mx, p.1 - my));
            px
        };
        let mut bad = Vec::new();
        for size in [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 12.0, 15.0, 16.0, 2.5, 3.3, 4.5, 6.7, 7.5] {
            let mut s = BrushSettings::preset("Pixel");
            s.size = size;
            let first = shape_at(&s, Pt::new(40.0, 40.0));
            'pos: for iy in 0..40 {
                for ix in 0..40 {
                    let at = Pt::new(40.0 + ix as f32 * 0.05, 40.0 + iy as f32 * 0.05);
                    if shape_at(&s, at) != first {
                        bad.push((size, at.x, at.y, first.len(), shape_at(&s, at).len()));
                        break 'pos;
                    }
                }
            }
        }
        assert!(bad.is_empty(), "shape changed (size, x, y, pixels before, after): {bad:?}");

        // The same holds for an image tip with anti-aliasing off (a pencil
        // holding the Flat Marker, say), turned and squashed.
        let tip = corner_tip();
        for size in [3.0, 8.0, 9.0, 13.0] {
            let s = BrushSettings {
                size,
                antialias: false,
                tip: "corner".into(),
                angle: 30.0,
                roundness: 0.7,
                ..Default::default()
            };
            let shape = |at: Pt| {
                let cov = s.dab_coverage_with(PaintMode::Paint, Some(&tip), at, 1.0).unwrap();
                let on: Vec<usize> = (0..cov.alpha.len()).filter(|&i| cov.alpha[i] > 0.0).collect();
                let first = on.first().copied().unwrap_or(0);
                on.iter().map(|i| i - first).collect::<Vec<_>>()
            };
            let first = shape(Pt::new(40.0, 40.0));
            assert!(!first.is_empty());
            for iy in 0..40 {
                for ix in 0..40 {
                    let at = Pt::new(40.0 + ix as f32 * 0.05, 40.0 + iy as f32 * 0.05);
                    assert_eq!(shape(at), first, "size {size} at {at:?}");
                }
            }
        }
    }

    #[test]
    fn coverage_outline_follows_any_shape() {
        let cov = |w: i32, h: i32, on: &[(i32, i32)]| {
            let mut alpha = vec![0.0; (w * h) as usize];
            for &(x, y) in on {
                alpha[(y * w + x) as usize] = 1.0;
            }
            DabCoverage { rect: IRect::new(10, 20, w, h), alpha }
        };
        let length =
            |segs: &[[Pt; 2]]| -> f32 { segs.iter().map(|[a, b]| (b.x - a.x).abs() + (b.y - a.y).abs()).sum() };
        // One pixel: four unit edges.
        let one = cov(3, 3, &[(1, 1)]).outline(DAB_MIN_ALPHA);
        assert_eq!(one.len(), 4);
        assert_eq!(length(&one), 4.0);
        // A 2 x 2 block is a square of side 2: four segments, perimeter 8.
        let block = cov(4, 4, &[(1, 1), (2, 1), (1, 2), (2, 2)]).outline(DAB_MIN_ALPHA);
        assert_eq!(block.len(), 4, "runs of edges merge: {block:?}");
        assert_eq!(length(&block), 8.0);
        // A ring has a hole: outer 3 x 3 square (12) plus the center pixel's (4).
        let ring: Vec<(i32, i32)> = (0..3).flat_map(|y| (0..3).map(move |x| (x, y))).filter(|&p| p != (1, 1)).collect();
        assert_eq!(length(&cov(3, 3, &ring).outline(DAB_MIN_ALPHA)), 16.0);
        // Two islands outline separately, and document space is the rect's.
        let two = cov(5, 1, &[(0, 0), (4, 0)]).outline(DAB_MIN_ALPHA);
        assert_eq!(length(&two), 8.0);
        assert!(two.iter().all(|[a, b]| a.x >= 10.0 && b.x <= 15.0 && a.y >= 20.0 && b.y <= 21.0));
        assert!(cov(2, 2, &[]).outline(DAB_MIN_ALPHA).is_empty());
    }

    /// The clone stamp paints what sits at the source offset, transparency
    /// included; smudge drags a color into empty space.
    #[test]
    fn deferred_samples_paint_exactly_like_immediate_ones() {
        for (name, size) in [("Soft Round", 300.0), ("Hard Round", 40.0), ("Chalk", 200.0)] {
            let l = Layer::new(1, "l", 600, 400);
            let mut s = BrushSettings::preset(name);
            s.size = size;
            let pts: Vec<StrokeSample> = (0..40)
                .map(|i| StrokeSample {
                    pos: Pt::new(50.0 + i as f32 * 12.0, 200.0 + (i as f32 * 0.4).sin() * 90.0),
                    pressure: 0.8,
                })
                .collect();
            // Seeded identically, so jitter matches between the two runs.
            let mut a = l.raster.clone();
            let mut ea = StrokeEngine::new(s.clone(), PaintMode::Paint, Rgba8::BLACK, &l, None);
            for p in &pts {
                ea.extend(&mut a, *p);
            }
            ea.finish(&mut a);
            let mut b = l.raster.clone();
            let mut eb = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
            for (i, p) in pts.iter().enumerate() {
                eb.extend_deferred(&mut b, *p);
                if i % 5 == 4 {
                    eb.flush(&mut b);
                }
            }
            eb.finish(&mut b);
            assert!(a.to_rgba() == b.to_rgba(), "{name} {size}: batched stroke differs");
        }
    }

    #[test]
    fn dither_ink_paints_whole_pixels_in_the_pattern() {
        let l = Layer::new(1, "l", 32, 32);
        let mut s = BrushSettings::preset("Pixel");
        s.size = 12.0;
        s.opacity = 0.5;
        s.dither = crate::filter::DitherPattern::Bayer2;
        let mut r = l.raster.clone();
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        e.extend(&mut r, StrokeSample { pos: Pt::new(16.0, 16.0), pressure: 1.0 });
        e.finish(&mut r);
        // Inside the dab: half the pixels, fully opaque, in a checkerboard.
        let mut painted = 0;
        for y in 12..20 {
            for x in 12..20 {
                let a = r.get_pixel(x, y).a;
                assert!(a == 0 || a == 255, "({x},{y}) is partial: {a}");
                if a == 255 {
                    painted += 1;
                    assert_eq!(r.get_pixel(x + 1, y).a, 0, "neighbors alternate at ({x},{y})");
                }
            }
        }
        assert_eq!(painted, 32);
    }

    #[test]
    fn pixel_perfect_drops_l_corners_and_shading_steps_once() {
        let l = Layer::new(1, "l", 16, 16);
        let mut s = BrushSettings::preset("Pixel");
        s.pixel_perfect = true;
        let mut r = l.raster.clone();
        let mut e = StrokeEngine::new(s.clone(), PaintMode::Paint, Rgba8::BLACK, &l, None);
        // Staircase input: right one, down one, right one, down one...
        let pts = [(2, 2), (3, 2), (3, 3), (4, 3), (4, 4), (5, 4)];
        for (x, y) in pts {
            e.extend(&mut r, StrokeSample { pos: Pt::new(x as f32 + 0.5, y as f32 + 0.5), pressure: 1.0 });
        }
        e.finish(&mut r);
        // The corners (3,2) and (4,3) are dropped; the diagonal chain stays.
        for (x, y) in [(2, 2), (3, 3), (4, 4), (5, 4)] {
            assert_eq!(r.get_pixel(x, y).a, 255, "({x},{y}) should be painted");
        }
        for (x, y) in [(3, 2), (4, 3)] {
            assert_eq!(r.get_pixel(x, y).a, 0, "({x},{y}) is an L-corner");
        }
        // Without pixel-perfect the corners are painted.
        s.pixel_perfect = false;
        let mut r2 = l.raster.clone();
        let mut e2 = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        for (x, y) in pts {
            e2.extend(&mut r2, StrokeSample { pos: Pt::new(x as f32 + 0.5, y as f32 + 0.5), pressure: 1.0 });
        }
        e2.finish(&mut r2);
        assert_eq!(r2.get_pixel(3, 2).a, 255);

        // Shading: a ramp of three; pixels step once per stroke however
        // many dabs land on them, and non-ramp colors are untouched.
        let ramp = vec![Rgba8::rgb(10, 10, 10), Rgba8::rgb(120, 120, 120), Rgba8::rgb(240, 240, 240)];
        let mut base = Layer::new(1, "l", 16, 16);
        base.raster.fill_rect(IRect::new(0, 0, 16, 16), ramp[0]);
        base.raster.set_pixel(8, 8, Rgba8::rgb(200, 0, 0));
        let mut r3 = base.raster.clone();
        let mut sh = BrushSettings::preset("Pixel");
        sh.size = 5.0;
        let mut e3 = StrokeEngine::new(sh, PaintMode::Shade, Rgba8::BLACK, &base, None).with_shading(ramp.clone(), 1);
        for _ in 0..3 {
            e3.extend(&mut r3, StrokeSample { pos: Pt::new(8.5, 8.5), pressure: 1.0 });
            e3.extend(&mut r3, StrokeSample { pos: Pt::new(9.5, 8.5), pressure: 1.0 });
        }
        e3.finish(&mut r3);
        assert_eq!(r3.get_pixel(9, 8), ramp[1], "stepped once");
        assert_eq!(r3.get_pixel(8, 8), Rgba8::rgb(200, 0, 0), "not in the ramp");
        assert_eq!(r3.get_pixel(0, 0), ramp[0], "outside the brush");
    }

    #[test]
    fn clone_and_smudge() {
        let mut src = Raster::new(64, 64);
        src.fill_rect(IRect::new(0, 0, 8, 8), Rgba8::new(10, 200, 30, 255));
        let l = layer();
        let mut s = BrushSettings::preset("Hard Round");
        s.size = 4.0;
        s.opacity = 1.0;
        s.flow = 1.0;
        // A plain 1 px rim, so the pixel under the pointer is covered in full.
        s.edge_feather = LEGACY_EDGE_FEATHER;
        let mut e = StrokeEngine::new(s.clone(), PaintMode::Clone, Rgba8::BLACK, &l, None).with_clone_source(
            Arc::new(src),
            -30,
            -30,
        );
        let mut r = l.raster.clone();
        e.extend(&mut r, StrokeSample { pos: Pt::new(34.0, 34.0), pressure: 1.0 });
        e.finish(&mut r);
        assert_eq!(r.get_pixel(34, 34), Rgba8::new(10, 200, 30, 255), "source (4,4) lands at (34,34)");
        let mut e2 = StrokeEngine::new(s.clone(), PaintMode::Clone, Rgba8::BLACK, &l, None).with_clone_source(
            Arc::new(Raster::new(64, 64)),
            0,
            0,
        );
        let mut r2 = l.raster.clone();
        e2.extend(&mut r2, StrokeSample { pos: Pt::new(34.0, 34.0), pressure: 1.0 });
        e2.finish(&mut r2);
        assert_eq!(r2.get_pixel(34, 34).a, 0, "a transparent source paints nothing");

        let mut base = l.clone();
        base.raster.fill_rect(IRect::new(0, 0, 20, 64), Rgba8::new(255, 0, 0, 255));
        let mut sm = s.clone();
        sm.opacity = 0.8;
        sm.spacing = 0.1;
        let mut e3 = StrokeEngine::new(sm, PaintMode::Smudge, Rgba8::BLACK, &base, None);
        let mut r3 = base.raster.clone();
        for x in 18..30 {
            e3.extend(&mut r3, StrokeSample { pos: Pt::new(x as f32, 32.0), pressure: 1.0 });
        }
        e3.finish(&mut r3);
        let p = r3.get_pixel(23, 32);
        assert!(p.a > 0 && p.r > 100, "red got dragged right: {p:?}");
        assert_eq!(r3.get_pixel(5, 32), Rgba8::new(255, 0, 0, 255), "untouched area stays");
    }

    #[test]
    fn blur_softens_an_edge_without_dark_fringes() {
        let l = layer();
        let mut base = l.clone();
        base.raster.fill_rect(IRect::new(0, 0, 32, 64), Rgba8::new(255, 0, 0, 255));
        let s = BrushSettings {
            size: 24.0,
            opacity: 1.0,
            flow: 1.0,
            spacing: 0.1,
            hardness: 0.5,
            ..BrushSettings::default()
        };
        let mut e = StrokeEngine::new(s, PaintMode::Blur, Rgba8::BLACK, &base, None);
        let mut r = base.raster.clone();
        for y in 20..44 {
            e.extend(&mut r, StrokeSample { pos: Pt::new(32.0, y as f32), pressure: 1.0 });
        }
        e.finish(&mut r);
        let (inside, outside) = (r.get_pixel(30, 32), r.get_pixel(33, 32));
        assert!(inside.a < 255 && outside.a > 0, "edge got soft: {inside:?} {outside:?}");
        assert!(outside.r > 200 && outside.g < 20, "no dark fringe, still red: {outside:?}");
        assert_eq!(r.get_pixel(5, 5), Rgba8::new(255, 0, 0, 255), "untouched area stays");
    }

    #[test]
    fn opacity_caps_buildup() {
        let l = layer();
        let mut raster = l.raster.clone();
        let s = BrushSettings {
            size: 10.0,
            flow: 1.0,
            opacity: 0.5,
            pressure_size: false,
            smoothing: 0.0,
            ..Default::default()
        };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        for x in 0..20 {
            e.extend(&mut raster, StrokeSample { pos: Pt::new(40.0 + x as f32, 50.0), pressure: 1.0 });
        }
        e.finish(&mut raster);
        let a = raster.get_pixel(50, 50).a;
        assert!((a as i32 - 128).abs() <= 2, "alpha {a}");
    }

    #[test]
    fn erase_and_selection() {
        let mut l = layer();
        l.raster.fill_rect(IRect::new(0, 0, 128, 128), Rgba8::WHITE);
        let mut raster = l.raster.clone();
        let sel = Arc::new(Mask::from_rect(128, 128, IRect::new(0, 0, 50, 128)));
        let s = BrushSettings { size: 20.0, flow: 1.0, pressure_size: false, ..Default::default() };
        let mut e = StrokeEngine::new(s, PaintMode::Erase, Rgba8::WHITE, &l, Some(sel));
        e.extend(&mut raster, StrokeSample { pos: Pt::new(50.0, 50.0), pressure: 1.0 });
        e.finish(&mut raster);
        assert_eq!(raster.get_pixel(45, 50).a, 0);
        assert_eq!(raster.get_pixel(55, 50).a, 255);
    }

    #[test]
    fn pixel_brush_is_one_pixel() {
        let l = layer();
        let mut raster = l.raster.clone();
        let s = BrushSettings::preset("Pixel");
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        e.extend(&mut raster, StrokeSample { pos: Pt::new(10.5, 10.5), pressure: 1.0 });
        e.finish(&mut raster);
        let mut count = 0;
        for y in 0..128 {
            for x in 0..128 {
                if raster.get_pixel(x, y).a != 0 {
                    count += 1;
                }
            }
        }
        assert_eq!(count, 1);
    }

    fn count_painted(raster: &Raster) -> usize {
        let mut n = 0;
        for y in 0..raster.height() as i32 {
            for x in 0..raster.width() as i32 {
                if raster.get_pixel(x, y).a != 0 {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn old_settings_without_new_fields_deserialize() {
        let json = r#"{"name":"Old","size":10.0,"hardness":1.0,"opacity":1.0,"flow":1.0,"spacing":0.1,
            "pressure_size":false,"pressure_opacity":false,"min_size":0.1,"smoothing":0.0,"antialias":true}"#;
        let b: BrushSettings = serde_json::from_str(json).unwrap();
        assert!(b.is_round());
        assert_eq!(b.roundness, 1.0);
        assert!(!b.texture_enabled);
        // A brush saved before the rim was adjustable keeps its 1 px rim, even
        // though a new brush starts softer.
        assert_eq!(b.edge_feather, LEGACY_EDGE_FEATHER);
        assert_eq!(BrushSettings::default().edge_feather, DEFAULT_EDGE_FEATHER);
        let back: BrushSettings =
            serde_json::from_str(&serde_json::to_string(&BrushSettings::default()).unwrap()).unwrap();
        assert_eq!(back.edge_feather, DEFAULT_EDGE_FEATHER);
    }

    /// The old fixed rim: a linear 1 px ramp ending half a pixel past the radius.
    fn legacy_falloff(dist: f32, r: f32, hardness: f32) -> f32 {
        let edge = (r - dist + 0.5).clamp(0.0, 1.0);
        if edge <= 0.0 {
            return 0.0;
        }
        if hardness >= 0.999 {
            return edge;
        }
        let d = dist / r;
        let soft = if d <= hardness {
            1.0
        } else {
            let t = ((d - hardness) / (1.0 - hardness)).clamp(0.0, 1.0);
            1.0 - t * t * (3.0 - 2.0 * t)
        };
        edge * soft
    }

    #[test]
    fn a_1px_feather_is_exactly_the_old_rim() {
        for r in [0.5, 1.0, 1.7, 3.0, 11.5, 80.0] {
            for hardness in [0.0, 0.3, 0.9, 1.0] {
                for i in 0..=400 {
                    let dist = (r + 2.0) * i as f32 / 400.0;
                    assert_eq!(
                        falloff(dist, r, hardness, true, LEGACY_EDGE_FEATHER),
                        legacy_falloff(dist, r, hardness),
                        "r {r} hardness {hardness} dist {dist}"
                    );
                }
            }
        }
    }

    #[test]
    fn wider_feathers_soften_the_rim_without_growing_the_dab() {
        let r = 12.0;
        let mut last_mid = 1.0;
        for feather in [1.0, 2.0, 3.0, 6.0, 12.0] {
            // Nothing outside the legacy outer edge, full strength at the center.
            assert_eq!(falloff(r + 0.5, r, 1.0, true, feather), 0.0);
            assert_eq!(falloff(r + 3.0, r, 1.0, true, feather), 0.0);
            assert_eq!(falloff(0.0, r, 1.0, true, feather), 1.0);
            // Falls monotonically, with no step anywhere.
            let mut prev = 1.0;
            for i in 0..=1000 {
                let f = falloff(r * 1.1 * i as f32 / 1000.0, r, 1.0, true, feather);
                assert!(f <= prev + 1e-6, "feather {feather}: rises at step {i}");
                assert!(prev - f < 0.5 / feather.max(1.0), "feather {feather}: steps at {i}");
                prev = f;
            }
            // A wider rim has already faded further one pixel inside the edge.
            let mid = falloff(r - 0.5, r, 1.0, true, feather);
            assert!(mid <= last_mid + 1e-6, "feather {feather}: not softer ({mid} > {last_mid})");
            last_mid = mid;
        }
        assert!(last_mid < 0.2);
    }

    #[test]
    fn feather_never_dims_the_center_of_a_small_brush() {
        for r in [0.5, 1.0, 1.5, 2.5, 4.0] {
            for feather in [1.0, 2.0, 8.0, MAX_EDGE_FEATHER] {
                assert_eq!(falloff(0.0, r, 1.0, true, feather), 1.0, "r {r} feather {feather}");
            }
        }
    }

    #[test]
    fn feather_does_not_touch_aliased_brushes() {
        for feather in [1.0, 2.0, MAX_EDGE_FEATHER] {
            assert_eq!(falloff(4.9, 5.0, 0.3, false, feather), 1.0);
            assert_eq!(falloff(5.1, 5.0, 0.3, false, feather), 0.0);
        }
        // Through the engine: an aliased dab paints the same pixels at any feather.
        let paint = |feather: f32| {
            let l = layer();
            let mut raster = l.raster.clone();
            let s = BrushSettings {
                size: 9.0,
                flow: 1.0,
                antialias: false,
                edge_feather: feather,
                pressure_size: false,
                ..Default::default()
            };
            let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
            e.extend(&mut raster, StrokeSample { pos: Pt::new(50.0, 50.0), pressure: 1.0 });
            e.finish(&mut raster);
            raster.to_rgba()
        };
        assert!(paint(1.0) == paint(MAX_EDGE_FEATHER));
    }

    #[test]
    fn default_brush_edge_is_softer_than_the_old_one_and_crisp_presets_are_not() {
        let default = BrushSettings::default();
        assert!(default.edge_feather > LEGACY_EDGE_FEATHER);
        for name in ["Pencil", "Ink Pen", "Pixel"] {
            assert_eq!(BrushSettings::preset(name).edge_feather, LEGACY_EDGE_FEATHER, "{name}");
        }
        // Counts the pixels along a row through the dab center that are neither
        // empty nor full: the width of the visible edge.
        let partial = |s: BrushSettings| {
            let l = layer();
            let mut raster = l.raster.clone();
            let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
            e.extend(&mut raster, StrokeSample { pos: Pt::new(64.5, 64.5), pressure: 1.0 });
            e.finish(&mut raster);
            (64..128).filter(|&x| (1..255).contains(&raster.get_pixel(x, 64).a)).count()
        };
        let base = BrushSettings { size: 40.0, flow: 1.0, hardness: 1.0, pressure_size: false, ..default };
        let old = partial(BrushSettings { edge_feather: LEGACY_EDGE_FEATHER, ..base.clone() });
        let new = partial(base);
        let wide = partial(BrushSettings { edge_feather: 6.0, ..BrushSettings { size: 40.0, ..Default::default() } });
        assert!(old <= 2, "old rim is {old} px");
        assert!(new > old, "default rim ({new} px) is not softer than the old one ({old} px)");
        assert!(wide > new, "6 px rim ({wide} px) is not wider than the default ({new} px)");
    }

    #[test]
    fn preview_follows_the_feather_and_ignores_it_when_aliased() {
        let render = |aa: bool, feather: f32| {
            let s = BrushSettings {
                size: 60.0,
                hardness: 1.0,
                antialias: aa,
                edge_feather: feather,
                pressure_size: false,
                ..Default::default()
            };
            render_preview(&s, None, None, Rgba8::BLACK, Rgba8::WHITE, 120, 40)
        };
        assert!(render(true, 1.0) != render(true, 6.0));
        assert!(render(false, 1.0) == render(false, 6.0));
    }

    #[test]
    fn clamp_keeps_the_feather_in_range() {
        let mut b = BrushSettings { edge_feather: 0.0, ..Default::default() };
        b.clamp();
        assert_eq!(b.edge_feather, LEGACY_EDGE_FEATHER);
        b.edge_feather = 99.0;
        b.clamp();
        assert_eq!(b.edge_feather, MAX_EDGE_FEATHER);
    }

    #[test]
    fn roundness_squashes_the_dab() {
        let l = layer();
        let mut raster = l.raster.clone();
        let s = BrushSettings {
            size: 40.0,
            flow: 1.0,
            hardness: 1.0,
            pressure_size: false,
            roundness: 0.25,
            angle: 0.0,
            ..Default::default()
        };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        e.extend(&mut raster, StrokeSample { pos: Pt::new(64.0, 64.0), pressure: 1.0 });
        e.finish(&mut raster);
        assert_ne!(raster.get_pixel(80, 64).a, 0, "wide axis");
        assert_eq!(raster.get_pixel(64, 80).a, 0, "squashed axis");
        // Rotate 90°: the long axis is now vertical.
        let mut raster = l.raster.clone();
        let s = BrushSettings { angle: 90.0, ..e.settings().clone() };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        e.extend(&mut raster, StrokeSample { pos: Pt::new(64.0, 64.0), pressure: 1.0 });
        e.finish(&mut raster);
        assert_eq!(raster.get_pixel(80, 64).a, 0);
        assert_ne!(raster.get_pixel(64, 80).a, 0);
    }

    #[test]
    fn tip_image_shapes_the_dab() {
        let l = layer();
        let mut raster = l.raster.clone();
        // A tip that only covers its left half.
        let mut alpha = vec![0.0; 16 * 16];
        for y in 0..16 {
            for x in 0..8 {
                alpha[y * 16 + x] = 1.0;
            }
        }
        let tip = Arc::new(TipImage::from_alpha("half", 16, 16, alpha));
        let s = BrushSettings { size: 32.0, flow: 1.0, pressure_size: false, tip: "half".into(), ..Default::default() };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None).with_tip(Some(tip));
        e.extend(&mut raster, StrokeSample { pos: Pt::new(64.0, 64.0), pressure: 1.0 });
        e.finish(&mut raster);
        assert_ne!(raster.get_pixel(56, 64).a, 0);
        assert_eq!(raster.get_pixel(72, 64).a, 0);
    }

    #[test]
    fn texture_lightens_coverage() {
        let l = layer();
        let s = BrushSettings {
            size: 20.0,
            flow: 1.0,
            hardness: 1.0,
            pressure_size: false,
            texture_enabled: true,
            texture: "g".into(),
            texture_depth: 1.0,
            texture_scale: 1.0,
            ..Default::default()
        };
        let tex = Arc::new(TipImage::from_alpha("g", 2, 1, vec![1.0, 0.0]));
        let mut raster = l.raster.clone();
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None).with_texture(Some(tex));
        e.extend(&mut raster, StrokeSample { pos: Pt::new(64.0, 64.0), pressure: 1.0 });
        e.finish(&mut raster);
        // Even columns hit grain=1 (full), odd columns grain=0 (nothing) with Multiply at depth 1.
        assert_eq!(raster.get_pixel(64, 64).a, 255);
        assert_eq!(raster.get_pixel(65, 64).a, 0);
    }

    #[test]
    fn scatter_spreads_dabs_and_stays_in_bounds() {
        let l = layer();
        let mut raster = l.raster.clone();
        let s = BrushSettings {
            size: 6.0,
            flow: 1.0,
            hardness: 1.0,
            pressure_size: false,
            smoothing: 0.0,
            scattering: true,
            scatter: 2.0,
            scatter_count: 4,
            scatter_both_axes: true,
            ..Default::default()
        };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None).with_seed(3);
        for x in 0..40 {
            e.extend(&mut raster, StrokeSample { pos: Pt::new(20.0 + x as f32, 64.0), pressure: 1.0 });
        }
        e.finish(&mut raster);
        let mut far = 0;
        for y in 0..128 {
            for x in 0..128 {
                if raster.get_pixel(x, y).a != 0 && (y - 64).abs() > 6 {
                    far += 1;
                }
            }
        }
        assert!(far > 20, "scatter should place paint off the stroke line ({far})");
        assert!(e.dab_count() > 40);
    }

    #[test]
    fn color_dynamics_varies_color() {
        let l = layer();
        let mut raster = l.raster.clone();
        let s = BrushSettings {
            size: 4.0,
            flow: 1.0,
            hardness: 1.0,
            // Small dabs only reach full alpha with the plain 1 px rim.
            edge_feather: LEGACY_EDGE_FEATHER,
            pressure_size: false,
            spacing: 2.0,
            smoothing: 0.0,
            color_dynamics: true,
            fg_bg_jitter: 1.0,
            ..Default::default()
        };
        let mut e =
            StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None).with_background(Rgba8::WHITE).with_seed(9);
        for x in 0..100 {
            e.extend(&mut raster, StrokeSample { pos: Pt::new(10.0 + x as f32, 64.0), pressure: 1.0 });
        }
        e.finish(&mut raster);
        let mut seen = std::collections::HashSet::new();
        for x in 0..128 {
            let p = raster.get_pixel(x, 64);
            if p.a == 255 {
                seen.insert(p.r);
            }
        }
        assert!(seen.len() > 3, "expected several distinct grays, got {seen:?}");
    }

    #[test]
    fn preview_renders_something() {
        let px = render_preview(&BrushSettings::preset("Chalk"), None, None, Rgba8::BLACK, Rgba8::WHITE, 120, 40);
        assert_eq!(px.len(), 120 * 40 * 4);
        assert!(px.chunks_exact(4).filter(|p| p[3] > 0).count() > 100);
        let r = Raster::from_rgba(120, 40, &px);
        assert!(count_painted(&r) > 100);
    }

    #[test]
    fn positive_angle_tilts_counter_clockwise_on_screen() {
        // A 45° tip: the long axis runs bottom-left → top-right on screen
        // (screen y down), i.e. through (+x, -y) and (-x, +y).
        let l = layer();
        let mut raster = l.raster.clone();
        let s = BrushSettings {
            size: 60.0,
            flow: 1.0,
            hardness: 1.0,
            pressure_size: false,
            roundness: 0.15,
            angle: 45.0,
            ..Default::default()
        };
        let mut e = StrokeEngine::new(s, PaintMode::Paint, Rgba8::BLACK, &l, None);
        e.extend(&mut raster, StrokeSample { pos: Pt::new(64.0, 64.0), pressure: 1.0 });
        e.finish(&mut raster);
        assert_ne!(raster.get_pixel(80, 48).a, 0, "up-right should be painted");
        assert_ne!(raster.get_pixel(48, 80).a, 0, "down-left should be painted");
        assert_eq!(raster.get_pixel(80, 80).a, 0, "down-right should be empty");
        assert_eq!(raster.get_pixel(48, 48).a, 0, "up-left should be empty");
    }
}
