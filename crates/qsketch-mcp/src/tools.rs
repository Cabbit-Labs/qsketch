//! The tools: what each is called, what it takes (a JSON schema, which the server also checks the arguments against)
//! and what it does. Every one answers in words what it changed, so an agent that cannot look still knows; `render` is
//! how it looks.
//!
//! Conventions, the same in every tool (and in `guide.md`): whole pixels, (0, 0) the top left one, y down; layers by
//! name or id; frames counted from 1, as the Timeline shows them; colors as `#rrggbb`, a palette letter or index, or a
//! name; angles in degrees, clockwise.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use qsketch_core::anim::NewFrame;
use qsketch_core::io::{self, anim_io, image_io};
use qsketch_core::mask::SelectionOp;
use qsketch_core::ops::{self, Anchor, GradientKind};
use qsketch_core::palette::{self, Palette};
use qsketch_core::raster::ResizeFilter;
use qsketch_core::vector::ShapePath;
use qsketch_core::{
    shape, warp, BlendMode, Composite, DocState, Document, IRect, Layer, LayerKind, Mask, Pt, Raster, Rgba8,
    TagDirection, TileSet,
};
use serde_json::{json, Value};

use crate::filters::{self, Chosen};
use crate::render::{Backdrop, Sheet, Zoom, MARGIN};
use crate::session::{count, letter, letter_index, numbers, wholes, Args, Reply, Session, FAR};

mod art;
mod cover;
mod looks;
pub(crate) mod model;
mod scatter;
pub(crate) mod seamless;
mod stroke;

pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    pub schema: fn() -> Value,
    pub run: fn(&mut Session, &Args) -> Result<Reply>,
}

pub fn list() -> Vec<Value> {
    TOOLS.iter().map(|t| json!({"name": t.name, "description": t.about, "inputSchema": (t.schema)()})).collect()
}

/// The longest side a document may have, the app's own limit.
const SIDE_MOST: u32 = 16_384;

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

// ---- the pieces of a schema that many tools share

fn color_prop(what: &str) -> Value {
    json!({"description": format!("{what}: \"#rrggbb\", \"#rrggbbaa\", a palette letter (\"a\") or index (0), a name (\"red\"), or \"transparent\"."), "anyOf": [{"type": "string"}, {"type": "integer", "minimum": 0}]})
}

fn layer_prop(what: &str) -> Value {
    json!({"description": format!("{what}: its name, or its id (scene shows both). Default: the active layer."), "anyOf": [{"type": "string"}, {"type": "integer"}]})
}

fn layers_prop(what: &str) -> Value {
    json!({"description": format!("{what}: a name, an id, or a list of them. A * in a name stands for anything (\"*\" is every layer). Default: the active layer."), "anyOf": [{"type": "string"}, {"type": "integer"}, {"type": "array", "items": {"anyOf": [{"type": "string"}, {"type": "integer"}]}}]})
}

/// A layer to look at alone.
fn only_prop() -> Value {
    json!({"description": "Only this layer or group, by its name or id. Default: every visible layer.", "anyOf": [{"type": "string"}, {"type": "integer"}]})
}

fn frame_prop(what: &str) -> Value {
    json!({"description": format!("{what}: a frame's number (the first is 1), a list of them, \"all\", or a tag's name. Default: the frame being shown."), "anyOf": [{"type": "integer", "minimum": 1}, {"type": "string"}, {"type": "array", "items": {"type": "integer", "minimum": 1}}]})
}

fn ints_prop(what: &str, n: usize) -> Value {
    json!({"description": what, "type": "array", "items": {"type": "integer"}, "minItems": n, "maxItems": n})
}

fn points_prop(what: &str) -> Value {
    json!({"description": what, "type": "array", "items": {"type": "array", "items": {"type": "integer"}, "minItems": 2, "maxItems": 2}})
}

fn choice(what: &str, words: &[&str]) -> Value {
    json!({"description": what, "type": "string", "enum": words})
}

fn text(what: &str) -> Value {
    json!({"description": what, "type": "string"})
}

fn yes(what: &str) -> Value {
    json!({"description": what, "type": "boolean"})
}

fn number(what: &str) -> Value {
    json!({"description": what, "type": "number"})
}

fn whole(what: &str, least: u32) -> Value {
    json!({"description": what, "type": "integer", "minimum": least})
}

// ---- helpers

fn file_path(a: &Args, key: &str) -> Result<Option<PathBuf>> {
    Ok(a.str(key)?.map(|p| {
        let p = match p.strip_prefix("~/").zip(std::env::var_os("HOME")) {
            Some((rest, home)) => PathBuf::from(home).join(rest),
            None => PathBuf::from(p),
        };
        std::path::absolute(&p).unwrap_or(p)
    }))
}

fn need_path(a: &Args) -> Result<PathBuf> {
    file_path(a, "path")?.ok_or_else(|| anyhow!("{} needs a path", a.tool))
}

fn make_room(path: &Path) -> Result<()> {
    match path.parent() {
        Some(dir) => std::fs::create_dir_all(dir).with_context(|| format!("making the folder {}", dir.display())),
        None => Ok(()),
    }
}

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

fn stem(path: &Path) -> String {
    path.file_stem().map_or("Untitled".into(), |s| s.to_string_lossy().into_owned())
}

fn title(path: &Path) -> String {
    path.file_name().map_or("Untitled".into(), |s| s.to_string_lossy().into_owned())
}

fn rect_said(r: IRect) -> String {
    format!("{} x {} at ({}, {})", r.w, r.h, r.x, r.y)
}

fn list_said(words: impl IntoIterator<Item = String>) -> String {
    let words: Vec<String> = words.into_iter().collect();
    if words.is_empty() {
        "none".into()
    } else {
        words.join(", ")
    }
}

/// Width and height within what a document may be.
fn sized(w: i32, h: i32) -> Result<(u32, u32)> {
    let most = SIDE_MOST as i32;
    if !(1..=most).contains(&w) || !(1..=most).contains(&h) {
        bail!("a picture is 1 to {most} pixels on a side, not {w} x {h}");
    }
    Ok((w as u32, h as u32))
}

/// A rectangle argument `[x, y, w, h]` that covers something.
fn rect_arg(a: &Args, key: &str) -> Result<Option<IRect>> {
    let Some([x, y, w, h]) = a.wholes::<4>(key, "[x, y, width, height]")? else { return Ok(None) };
    if w < 1 || h < 1 {
        bail!("{key:?} is [x, y, width, height], with a width and a height of 1 or more, not {w} x {h}");
    }
    Ok(Some(IRect::new(x, y, w, h)))
}

fn points_arg(a: &Args, key: &str) -> Result<Vec<[i32; 2]>> {
    let bad = || anyhow!("{key:?} is a list of points, as [[x, y], ...], in whole numbers");
    let list = a.need(key)?.as_array().ok_or_else(bad)?;
    list.iter().map(|p| wholes::<2>(p).ok_or_else(bad)).collect()
}

/// The frames an argument names, counted from 0: the one being shown when it is not given.
fn frames_arg(s: &Session, a: &Args) -> Result<Vec<usize>> {
    let d = s.state();
    let n = d.frame_count();
    let one = |v: &Value| match v.as_u64() {
        Some(f) if f >= 1 && f as usize <= n => Ok(f as usize - 1),
        _ => Err(anyhow!("there is no frame {v}: the document has {}, counted from 1", count(n, "frame"))),
    };
    match a.get("frame") {
        None => Ok(vec![d.frame]),
        Some(Value::String(w)) if w == "all" => Ok((0..n).collect()),
        Some(Value::String(w)) => match (d.tags.iter().find(|t| t.name == *w), w.parse::<u64>()) {
            (Some(t), _) => Ok((t.from..=t.to.min(n - 1)).collect()),
            (None, Ok(f)) => Ok(vec![one(&json!(f))?]),
            (None, Err(_)) => bail!(
                "\"frame\" is a number, a list, \"all\" or a tag's name, not {w:?}; the tags are: {}",
                list_said(d.tags.iter().map(|t| format!("{:?}", t.name)))
            ),
        },
        Some(Value::Array(list)) if !list.is_empty() => list.iter().map(one).collect(),
        Some(v) => Ok(vec![one(v)?]),
    }
}

fn one_frame(s: &Session, a: &Args) -> Result<usize> {
    match frames_arg(s, a)?.as_slice() {
        [f] => Ok(*f),
        many => bail!("name one frame here, not {}", many.len()),
    }
}

/// The layers an argument names, every one of which can be drawn on.
fn paintable_layers(s: &mut Session, a: &Args) -> Result<Vec<usize>> {
    let layers = match a.get("layers") {
        Some(v) => {
            let named = s.layers(v)?;
            // ("*" is every layer that has pixels: the groups it also names come to nothing by themselves)
            let have = |i: &usize| s.state().layers[*i].owns_pixels();
            let with: Vec<usize> = named.iter().copied().filter(have).collect();
            if with.is_empty() {
                named
            } else {
                with
            }
        }
        None => vec![s.state().active],
    };
    layers.iter().try_for_each(|&i| s.paintable(i))?;
    Ok(layers)
}

/// Sets the pixels `mask` covers to `color` (see-through clears them), as the app's Fill does: within the selection,
/// and only where there are pixels already when the layer's transparency is locked.
fn put(d: &mut DocState, layer: usize, mask: &Mask, color: Rgba8) {
    let selection = d.selection.take();
    let within = match &selection {
        Some(sel) => mask.intersect(sel),
        None => mask.clone(),
    };
    if !within.is_empty() {
        d.selection = Some(Arc::new(within));
        ops::fill(d, layer, color);
        d.layers[layer].raster.prune_empty_tiles();
    }
    d.selection = selection;
}

/// Refuses to clear pixels where that would do nothing.
fn can_clear(s: &Session, layers: &[usize]) -> Result<()> {
    match layers.iter().map(|&i| &s.state().layers[i]).find(|l| l.props.alpha_locked) {
        Some(l) => bail!(
            "{:?} has its transparency locked, so nothing on it can be cleared: set_layer with \"alpha_locked\": false first",
            l.name()
        ),
        None => Ok(()),
    }
}

/// ` in 3 pictures`, when it was more than the one shown on each layer.
fn cels_said(done: usize, layers: usize) -> String {
    if done > layers {
        format!(" in {}", count(done, "picture"))
    } else {
        String::new()
    }
}

fn describe_all(s: &Session, layers: &[usize]) -> String {
    layers.iter().map(|&i| s.describe(i)).collect::<Vec<_>>().join("\n")
}

fn mirrored(m: Mask, how: &str) -> Mask {
    let m = if matches!(how, "x" | "both") { m.union(&m.flipped_h()) } else { m };
    if matches!(how, "y" | "both") {
        m.union(&m.flipped_v())
    } else {
        m
    }
}

const MIRRORS: [&str; 4] = ["none", "x", "y", "both"];

fn mirror_prop() -> Value {
    choice("Draw it again mirrored about the canvas's middle: x (left to right), y (top to bottom) or both.", &MIRRORS)
}

fn unsaved(s: &Session, a: &Args) -> Result<()> {
    if s.doc.is_modified() && !a.on("discard")? {
        bail!("the open document has changes that are not saved: save_document keeps them, or \"discard\": true drops them");
    }
    Ok(())
}

// ---- the document

fn guide(_: &mut Session, a: &Args) -> Result<Reply> {
    let Some(topic) = a.str("topic")? else { return Ok(Reply::text(crate::GUIDE)) };
    let want = topic.to_lowercase();
    if want.contains("filter") {
        return Ok(Reply::text(filters::guide()));
    }
    let sections: Vec<&str> = crate::GUIDE.split("\n## ").skip(1).collect();
    let head = |s: &str| s.lines().next().unwrap_or("").to_string();
    match sections.iter().find(|s| head(s).to_lowercase().contains(&want)) {
        Some(s) => Ok(Reply::text(format!("## {s}"))),
        None => bail!("no topic {topic:?}; the topics are: {}, Filters", list_said(sections.iter().map(|s| head(s)))),
    }
}

/// A palette from a preset's name or a list of colors.
fn palette_from(s: &mut Session, v: &Value) -> Result<Palette> {
    match v {
        Value::String(name) => {
            let (want, all) = (name.to_lowercase(), palette::presets());
            let named = |p: &&Palette| p.name.to_lowercase() == want || p.name.to_lowercase().starts_with(&want);
            all.iter().find(named).cloned().ok_or_else(|| {
                let names = list_said(all.iter().map(|p| p.name.clone()));
                anyhow!("{name:?} is not a palette; the palettes are: {names}. Or give a list of colors")
            })
        }
        Value::Array(list) if !list.is_empty() && list.len() <= palette::MAX_COLORS => {
            let colors = list.iter().map(|c| s.color(c)).collect::<Result<Vec<_>>>()?;
            Ok(Palette::new("", colors))
        }
        other => {
            bail!("a palette is a preset's name or a list of 1 to {} colors, not {other}", palette::MAX_COLORS)
        }
    }
}

fn new_document(s: &mut Session, a: &Args) -> Result<Reply> {
    unsaved(s, a)?;
    let [w, h] = a.wholes::<2>("size", "[width, height]")?.ok_or_else(|| anyhow!("new_document needs a size"))?;
    let (w, h) = sized(w, h)?;
    let palette = a.get("palette").map(|v| palette_from(s, v)).transpose()?;
    // (a palette's letters can name the background)
    let was = s.state().palette.clone();
    s.doc.state_mut().palette = palette.clone().unwrap_or_default();
    let background = a.color(s, "background");
    s.doc.state_mut().palette = was;
    let mut state = DocState::new(w, h, background?);
    state.palette = palette.unwrap_or_default();
    s.doc = Document::from_state(state, "Untitled", None, "New");
    s.checkpoints.clear();
    model::opened(s);
    Ok(Reply::text(format!(
        "A new document, {w} x {h}, with one layer, {:?}.\n{}\nNext: draw_pixels, draw_shape or fill, then render.",
        s.state().layers[0].name(),
        s.palette_lines()
    )))
}

fn open_document(s: &mut Session, a: &Args) -> Result<Reply> {
    unsaved(s, a)?;
    let path = need_path(a)?;
    if !path.is_file() {
        bail!("there is no file {}", path.display());
    }
    let reading = || format!("reading {}", path.display());
    let (state, meta, warnings) = match a.wholes::<2>("cell", "[width, height]")? {
        Some([w, h]) => {
            let sheet = image_io::import(&path).with_context(reading)?;
            if w < 1 || h < 1 || w as u32 > sheet.width() || h as u32 > sheet.height() {
                let (sw, sh) = (sheet.width(), sheet.height());
                bail!("a cell of {w} x {h} does not fit the sheet, which is {sw} x {sh}");
            }
            let frames = a.whole("count", 1, 10_000)?.unwrap_or(0) as usize;
            let ms = a.whole("ms", 1, 65_535)?.unwrap_or(100);
            (anim_io::from_sheet(&stem(&path), &sheet, w as u32, h as u32, frames, ms), Default::default(), Vec::new())
        }
        None => io::open_full(&path).with_context(reading)?,
    };
    sized(state.width as i32, state.height as i32)?;
    // (a flat picture opened is a new document made from it: saving never writes over the picture)
    let own = io::is_document(&path) && a.get("cell").is_none();
    s.doc = Document::from_state(state, title(&path), own.then(|| path.clone()), "Open");
    s.doc.apply_meta(meta);
    s.checkpoints.clear();
    if own {
        s.touched(&path);
    }
    s.notes.extend(warnings);
    model::opened(s);
    Ok(Reply::text(format!("Opened {}\n{}", path.display(), scene_text(s))))
}

fn save_document(s: &mut Session, a: &Args) -> Result<Reply> {
    let mut path = match file_path(a, "path")?.or_else(|| s.doc.path.clone()) {
        Some(p) => p,
        None => bail!("this document has no file yet: give a path, as /path/to/picture.qsk"),
    };
    if path.extension().is_none() {
        path.set_extension(io::NATIVE_EXTENSION);
    }
    if !io::is_document(&path) {
        bail!(
            "save_document writes .qsk (which keeps everything), .ase, .aseprite and .psd, not {}: export writes pictures",
            path.display()
        );
    }
    s.may_write(&path, a.on("overwrite")?)?;
    make_room(&path)?;
    let copy = a.on("copy")?;
    s.notes.extend(io::compat_warnings(&path, s.state()));
    io::save_document_with_meta(&path, s.state(), s.doc.meta()).with_context(|| path.display().to_string())?;
    s.touched(&path);
    if !copy {
        s.doc.title = title(&path);
        s.doc.path = Some(path.clone());
        s.doc.stats.saves += 1;
        s.doc.mark_saved();
    }
    let kept = if copy { " a copy to" } else { "" };
    Ok(Reply::text(format!("Saved{kept} {} ({})", path.display(), io::format_name(&path))))
}

/// The document with only layer `i` showing (and, for a group, what is in it).
fn alone(d: &DocState, i: usize) -> DocState {
    let mut d = d.clone();
    let (block, groups) = (d.block(i), d.ancestors(i));
    for (k, l) in d.layers.iter_mut().enumerate() {
        l.props.visible = k == i || groups.contains(&l.props.id) || (block.contains(&k) && l.props.visible);
        l.props.clipped &= k != i;
    }
    d
}

const EXPORTS: [&str; 7] = ["auto", "image", "animation", "frames", "sheet", "tileset", "palette"];

fn export(s: &mut Session, a: &Args) -> Result<Reply> {
    let mut path = need_path(a)?;
    if path.extension().is_none() {
        path.set_extension("png");
    }
    let ext = extension(&path);
    if io::is_document(&path) {
        bail!("export writes pictures: save_document writes .{ext} (\"copy\": true leaves the document's own file be)");
    }
    let palette_file = ext != "png" && palette::SAVE_EXTENSIONS.contains(&ext.as_str());
    let kind = match a.word("kind", &EXPORTS)? {
        "auto" if palette_file => "palette",
        "auto" if matches!(ext.as_str(), "gif" | "apng") && s.state().is_animated() => "animation",
        "auto" => "image",
        kind => kind,
    };
    let overwrite = a.on("overwrite")?;
    let scale = a.whole("scale", 1, 16)?.unwrap_or(1);
    let must_be_png =
        |what: &str| if ext == "png" { Ok(()) } else { Err(anyhow!("{what} is written as .png, not .{ext}")) };
    let mut doc = s.state().clone();
    doc.sync_cels();
    if a.get("layer").is_some() {
        doc = alone(&doc, s.layer(a, "layer")?);
    }
    // (all of them unless told otherwise, but for what holds one)
    let frames = match (a.get("frame"), kind) {
        (None, "animation" | "frames" | "sheet") => (0..doc.frame_count()).collect(),
        _ => frames_arg(s, a)?,
    };
    let done = AtomicUsize::new(0);
    let render = |which: &[usize]| anim_io::render(&doc, which, scale, &done);
    let size = |f: &anim_io::Frames| format!("{} x {}", f.width, f.height);
    let mut wrote = vec![path.clone()];
    let said = match kind {
        "palette" => {
            if s.state().palette.is_empty() {
                bail!("the document has no palette to write");
            }
            if !palette::SAVE_EXTENSIONS.contains(&ext.as_str()) {
                bail!("a palette is written as .{}, not .{ext}", palette::SAVE_EXTENSIONS.join(", ."));
            }
            s.may_write(&path, overwrite)?;
            make_room(&path)?;
            palette::save(&path, &s.state().palette)?;
            count(s.state().palette.len(), "color")
        }
        "image" => {
            if !(io::is_export_image(&path) || ext == "gif") {
                let known = io::EXPORT_EXTENSIONS.join(", .");
                bail!(".{ext} is not a picture export can write; it writes .{known}, .gif and .apng");
            }
            let [_] = frames.as_slice() else {
                bail!("one picture holds one frame: \"kind\" animation, frames or sheet holds several");
            };
            s.may_write(&path, overwrite)?;
            make_room(&path)?;
            let f = render(&frames)?;
            image_io::export_raster(&path, &Raster::from_rgba(f.width, f.height, &f.frames[0].rgba))?;
            if matches!(ext.as_str(), "jpg" | "jpeg" | "bmp") {
                s.notes.push(format!("{} has no transparency: see-through pixels are white", io::format_name(&path)));
            }
            size(&f)
        }
        "animation" => {
            if !matches!(ext.as_str(), "gif" | "apng" | "png") {
                bail!("an animation is written as .gif, .apng or .png (an APNG), not .{ext}");
            }
            s.may_write(&path, overwrite)?;
            make_room(&path)?;
            let f = render(&frames)?;
            let repeat = a.flag("repeat")?.unwrap_or(true);
            if ext == "gif" {
                if (f.width.max(f.height)) > u16::MAX as u32 {
                    bail!("a GIF is at most {} on a side", u16::MAX);
                }
                anim_io::write_gif(&f, &path, repeat, &done)?;
            } else {
                anim_io::write_apng(&f, &path, repeat, &done)?;
            }
            format!("{} of {}", count(f.frames.len(), "frame"), size(&f))
        }
        "frames" => {
            must_be_png("a run of frames")?;
            let (dir, name) = (path.parent().unwrap_or(Path::new(".")), stem(&path));
            wrote = frames.iter().map(|f| dir.join(format!("{name}_{:04}.png", f + 1))).collect();
            wrote.iter().try_for_each(|p| s.may_write(p, overwrite))?;
            let f = render(&frames)?;
            wrote = anim_io::write_sequence(&f, dir, &name, &done)?;
            format!("{} of {}", count(wrote.len(), "picture"), size(&f))
        }
        "sheet" => {
            must_be_png("a sheet")?;
            let layout = match a.word("layout", &["grid", "horizontal", "vertical"])? {
                "horizontal" => anim_io::SheetLayout::Horizontal,
                "vertical" => anim_io::SheetLayout::Vertical,
                _ => anim_io::SheetLayout::Grid,
            };
            let opts = anim_io::SheetOptions {
                layout,
                columns: a.whole("columns", 1, 1000)?.unwrap_or(0),
                padding: a.whole("padding", 0, 256)?.unwrap_or(0),
                border: a.whole("border", 0, 256)?.unwrap_or(0),
                json: a.flag("json")?.unwrap_or(true),
            };
            if opts.json {
                wrote.push(path.with_extension("json"));
            }
            wrote.iter().try_for_each(|p| s.may_write(p, overwrite))?;
            make_room(&path)?;
            let f = render(&frames)?;
            anim_io::write_sheet(&f, &path, &opts, &doc, &stem(&path), &done)?;
            let (across, down) = anim_io::sheet_grid(layout, opts.columns, frames.len());
            format!("{} of {}, {across} across and {down} down", count(frames.len(), "frame"), size(&f))
        }
        _ => {
            must_be_png("a tileset")?;
            let [w, h] = a
                .wholes::<2>("cell", "[width, height]")?
                .ok_or_else(|| anyhow!("a tileset is cut on a grid: \"cell\" gives a tile's size, as [16, 16]"))?;
            let (w, h) = sized(w, h)?;
            let [_] = frames.as_slice() else { bail!("a tileset is cut from one frame") };
            wrote.extend([path.with_extension("csv"), path.with_extension("json")]);
            wrote.iter().try_for_each(|p| s.may_write(p, overwrite))?;
            make_room(&path)?;
            let t = ops::build_tileset(&qsketch_core::anim::render_frame(&doc, frames[0]), w, h, true);
            image_io::export_raster(&path, &t.sheet)?;
            // (the same two files as the app's File, Export Tileset)
            let row = |r: &[u32]| r.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
            std::fs::write(&wrote[1], t.map.chunks(t.map_w.max(1) as usize).map(row).collect::<Vec<_>>().join("\n"))?;
            let about = json!({
                "tilewidth": w, "tileheight": h, "columns": t.columns, "tilecount": t.tile_count,
                "image": title(&path),
                "map": {"width": t.map_w, "height": t.map_h, "data": t.map},
                "flipflags": {"h": ops::TILE_FLIP_H, "v": ops::TILE_FLIP_V},
            });
            std::fs::write(&wrote[2], serde_json::to_string_pretty(&about)?)?;
            format!("{} of {w} x {h} (tile 0 is the empty one)", count(t.tile_count as usize, "tile"))
        }
    };
    wrote.iter().for_each(|p| s.touched(p));
    let names = match wrote.as_slice() {
        [first, .., last] if kind == "frames" => format!("{} to {}", first.display(), last.display()),
        all => list_said(all.iter().map(|p| p.display().to_string())),
    };
    Ok(Reply::text(format!("Exported {names}: {said}")))
}

fn layer_line(s: &Session, i: usize) -> String {
    let d = s.state();
    let (l, p) = (&d.layers[i], &d.layers[i].props);
    let mut marks = Vec::new();
    let mut mark = |on: bool, what: &str| {
        if on {
            marks.push(what.to_string());
        }
    };
    mark(i == d.active, "active");
    mark(!p.visible, "hidden");
    mark(p.locked, "locked");
    mark(p.alpha_locked, "transparency locked");
    mark(p.clipped, "clipped to the layer below");
    mark(l.mask.is_some(), if p.mask_enabled { "has a mask" } else { "has a mask, off" });
    mark(!p.style.is_off(), &format!("effects: {}", looks::effects_said(&p.style)));
    mark(p.continuous, "continuous");
    let kind = match p.kind {
        LayerKind::Raster => String::new(),
        LayerKind::Tilemap => {
            let tiles = p.tilemap.as_ref().and_then(|t| d.tilesets.get(t.tileset));
            tiles.map_or("tilemap".into(), |t| format!("tilemap of {} x {}", t.tile_w, t.tile_h))
        }
        LayerKind::Adjustment => {
            p.adjustment.as_ref().map_or("adjustment".into(), |f| format!("adjustment: {}", filters::summed_up(f)))
        }
        kind => format!("{kind:?}").to_lowercase(),
    };
    mark(!kind.is_empty(), &kind);
    if p.opacity < 1.0 {
        marks.push(format!("opacity {:.2}", p.opacity));
    }
    if p.blend != BlendMode::Normal && !(l.is_group() && p.blend == BlendMode::PassThrough) {
        marks.push(p.blend.label().to_lowercase());
    }
    let held = if l.owns_pixels() { s.describe(i) } else { format!("{:?}", l.name()) };
    let marks = if marks.is_empty() { String::new() } else { format!(" ({})", marks.join(", ")) };
    format!("{}id {}  {held}{marks}", "  ".repeat(d.depth(i) + 1), p.id)
}

fn scene_text(s: &Session) -> String {
    let d = s.state();
    let file = s.doc.path.as_ref().map_or("no file yet".into(), |p| p.display().to_string());
    let changed = if s.doc.is_modified() { ", changed since it was saved" } else { "" };
    let mut out = format!("{} x {} pixels, {file}{changed}", d.width, d.height);
    if d.pixel_aspect != [1, 1] {
        out += &format!("\nPixels are {}:{}", d.pixel_aspect[0], d.pixel_aspect[1]);
    }
    out += &format!("\n{}, top first:", count(d.layers.len(), "layer"));
    for i in (0..d.layers.len()).rev() {
        out += &format!("\n{}", layer_line(s, i));
    }
    if d.is_animated() {
        let ms: Vec<String> = (0..d.frame_count()).map(|f| d.frame_duration(f).to_string()).collect();
        out +=
            &format!("\n{} (showing frame {}), milliseconds: {}", count(ms.len(), "frame"), d.frame + 1, ms.join(", "));
    }
    for t in &d.tags {
        out += &format!(
            "\n  tag {:?}: frames {} to {}, {}",
            t.name,
            t.from + 1,
            t.to + 1,
            t.direction.label().to_lowercase()
        );
    }
    if let Some(m) = &d.selection {
        out += &format!("\nSelected: within {}", rect_said(m.bounds()));
    }
    for sl in &d.slices {
        out += &format!("\nSlice {:?}: {}", sl.name, rect_said(sl.rect));
    }
    out + "\n" + &s.palette_lines()
}

fn scene(s: &mut Session, _: &Args) -> Result<Reply> {
    Ok(Reply::text(scene_text(s)))
}

// ---- layers

fn blend_arg(a: &Args) -> Result<Option<BlendMode>> {
    let Some(said) = a.str("blend")? else { return Ok(None) };
    let plain = |t: &str| t.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    let all = || BlendMode::ALL.into_iter().chain([BlendMode::PassThrough]);
    all().find(|m| plain(&format!("{m:?}")) == plain(said) || plain(m.label()) == plain(said)).map(Some).ok_or_else(
        || anyhow!("{said:?} is not a blend mode; they are: {}", list_said(all().map(|m| m.label().to_lowercase()))),
    )
}

fn props_schema(mut more: Value) -> Value {
    let common = json!({
        "opacity": number("0 (not seen) to 1 (solid)."),
        "blend": text("The blend mode: normal, multiply, screen, overlay, linear dodge, color..."),
        "visible": yes("Whether it shows."),
        "locked": yes("Whether it is safe from every edit."),
        "alpha_locked": yes("Whether its transparency is locked: drawing then changes only pixels already there. Good for shading a finished shape."),
        "clipped": yes("Whether it shows only where the layer below has pixels."),
        "continuous": yes("Animation: whether a new frame goes on with this layer's picture, linked, as a background does."),
        "notes": text("Free notes kept with the layer."),
    });
    if let (Some(p), Some(m)) = (more.as_object_mut(), common.as_object()) {
        p.extend(m.clone());
    }
    more
}

/// Sets what the arguments give of a layer's properties; answers whether any was given.
fn set_props(l: &mut Layer, a: &Args, blend: Option<BlendMode>) -> Result<bool> {
    let group = l.is_group();
    let p = &mut l.props;
    if let Some(o) = a.num("opacity")? {
        if !(0.0..=1.0).contains(&o) {
            bail!("\"opacity\" is from 0 to 1, not {o}");
        }
        p.opacity = o as f32;
    }
    if let Some(b) = blend {
        if b == BlendMode::PassThrough && !group {
            bail!("pass through is a group's blend mode, and {:?} is not a group", p.name);
        }
        p.blend = b;
    }
    let set = |key: &str, to: &mut bool| -> Result<()> {
        *to = a.flag(key)?.unwrap_or(*to);
        Ok(())
    };
    set("visible", &mut p.visible)?;
    set("locked", &mut p.locked)?;
    set("alpha_locked", &mut p.alpha_locked)?;
    set("clipped", &mut p.clipped)?;
    set("continuous", &mut p.continuous)?;
    if let Some(n) = a.str("notes")? {
        p.notes = n.to_string();
    }
    let keys = ["opacity", "blend", "visible", "locked", "alpha_locked", "clipped", "continuous", "notes"];
    Ok(keys.iter().any(|k| a.get(k).is_some()))
}

fn add_layer(s: &mut Session, a: &Args) -> Result<Reply> {
    let picture = match file_path(a, "image")? {
        Some(p) => Some((image_io::import(&p).with_context(|| format!("reading {}", p.display()))?, stem(&p))),
        None => None,
    };
    let group = a.on("group")?;
    if group && picture.is_some() {
        bail!("a group has no pixels of its own: add the picture as a layer into it");
    }
    let [x, y] = a.point("at")?.unwrap_or([0, 0]);
    let above = a.get("above").map(|_| s.layer(a, "above")).transpose()?;
    let blend = blend_arg(a)?;
    let adjustment = a.get("adjustment").map(|v| looks::adjustment(s, v, None)).transpose()?;
    if adjustment.is_some() && (group || picture.is_some()) {
        bail!("an adjustment layer has no pixels and no members: leave out \"group\" and \"image\"");
    }
    let name = match (a.str("name")?.map(str::trim).filter(|n| !n.is_empty()), &picture) {
        (Some(n), _) => s.fresh_name(n),
        (None, Some((_, stem))) => s.fresh_name(&stem.clone()),
        (None, None) => {
            let plain = if group { "Group" } else { "Layer" };
            s.state().unique_layer_name(adjustment.as_ref().map_or(plain, |f| f.name()))
        }
    };
    let d = s.doc.state_mut();
    d.add_layer(name, above);
    let i = d.active;
    if group {
        d.layers[i].props.kind = LayerKind::Group;
        d.layers[i].props.blend = BlendMode::PassThrough;
    }
    if let Some(f) = adjustment {
        looks::make_adjustment(d, i, f);
    }
    set_props(&mut d.layers[i], a, blend)?;
    if let Some((r, _)) = picture {
        let (w, h) = (d.width, d.height);
        let whole = IRect::new(x, y, r.width() as i32, r.height() as i32);
        d.layers[i].raster = r.with_canvas_size(w, h, x, y);
        if whole.intersect(&d.rect()) != whole {
            s.notes.push(format!("the picture is {} and hangs off the canvas, which is {w} x {h}", rect_said(whole)));
        }
    }
    let l = &s.state().layers[i];
    let place = match l.props.parent.and_then(|p| s.state().layer_by_id(p)) {
        Some(g) => format!(", in the group {:?}", g.name()),
        None => String::new(),
    };
    let said = match &l.props.adjustment {
        _ if group => format!("{:?}, a group", l.name()),
        Some(f) => {
            let masked = if l.mask.is_some() { ", with the selection as its mask" } else { "" };
            format!("{:?}, an adjustment layer of {}{masked}", l.name(), filters::summed_up(f))
        }
        None => s.describe(i),
    };
    Ok(Reply::edit("Add Layer", format!("Added {said} (id {}){place}. It is the active layer.", l.id())))
}

fn set_layer(s: &mut Session, a: &Args) -> Result<Reply> {
    let layers = match a.get("layers") {
        Some(v) => s.layers(v)?,
        None => vec![s.state().active],
    };
    let blend = blend_arg(a)?;
    let mut any = a.on("active")?;
    if let Some(name) = a.str("name")? {
        let [i] = layers.as_slice() else { bail!("\"name\" is for one layer, and these are {}", layers.len()) };
        if s.state().layers[*i].name() != name {
            let name = s.fresh_name(name);
            s.doc.state_mut().layers[*i].props.name = name;
        }
        any = true;
    }
    for &i in &layers {
        looks::may_restyle(s, a, i)?;
        any |= set_props(&mut s.doc.state_mut().layers[i], a, blend)?;
        if let Some(v) = a.get("adjustment") {
            looks::set_adjustment(s, i, v)?;
            any = true;
        }
        if let Some(v) = a.get("effects") {
            looks::set_effects(s, i, v)?;
            any = true;
        }
    }
    if !any {
        bail!("say what to set: name, opacity, blend, visible, locked, alpha_locked, clipped, continuous, notes, adjustment, effects or active");
    }
    if a.on("active")? {
        let [i] = layers.as_slice() else { bail!("\"active\" is for one layer, and these are {}", layers.len()) };
        s.doc.state_mut().active = *i;
    }
    let lines: Vec<String> = layers.iter().rev().map(|&i| layer_line(s, i)).collect();
    // (which layer is active is where one is, not an edit)
    let only_active = a.map.keys().all(|k| k == "active" || k == "layers");
    let text = format!("Now:\n{}", lines.join("\n"));
    Ok(if only_active { Reply::text(text) } else { Reply::edit("Layer Properties", text) })
}

const ARRANGE: [&str; 10] =
    ["move", "duplicate", "delete", "group", "ungroup", "merge_down", "merge_visible", "flatten", "rasterize", "clear"];

/// Where a `move` puts a layer: the place in the stack, and the group.
fn destination(s: &Session, a: &Args, i: usize) -> Result<(usize, Option<u64>)> {
    let given: Vec<&str> = ["above", "below", "into", "to"].into_iter().filter(|k| a.get(k).is_some()).collect();
    let [key] = given.as_slice() else {
        bail!(
            "say where to, with one of \"above\" or \"below\" (a layer), \"into\" (a group) or \"to\" (top or bottom)"
        );
    };
    let d = s.state();
    if *key == "to" {
        let parent = d.layers[i].props.parent;
        let span = d.parent_span(parent);
        return Ok((if a.word("to", &["top", "bottom"])? == "top" { span.end } else { span.start }, parent));
    }
    let other = s.layer(a, key)?;
    if other == i || d.is_descendant_of(other, d.layers[i].id()) {
        bail!("{:?} cannot be moved to a place by or in itself", d.layers[i].name());
    }
    Ok(match *key {
        "above" => (d.block(other).end, d.layers[other].props.parent),
        "below" => (d.block(other).start, d.layers[other].props.parent),
        _ if d.layers[other].is_group() => (other, Some(d.layers[other].id())),
        _ => bail!("{:?} is not a group", d.layers[other].name()),
    })
}

fn arrange_layers(s: &mut Session, a: &Args) -> Result<Reply> {
    let action = a.word("action", &ARRANGE)?;
    let layers = match a.get("layers") {
        Some(v) => s.layers(v)?,
        None => vec![s.state().active],
    };
    let one = || match layers.as_slice() {
        [i] => Ok(*i),
        many => Err(anyhow!("{action} takes one layer, and these are {}", many.len())),
    };
    let ids: Vec<u64> = layers.iter().map(|&i| s.state().layers[i].id()).collect();
    let name = s.state().layers[layers[0]].name().to_string();
    let locked = |s: &Session, i: usize| {
        let l = &s.state().layers[i];
        if l.locked() {
            Err(anyhow!("{:?} is locked: set_layer with \"locked\": false unlocks it", l.name()))
        } else {
            Ok(())
        }
    };
    match action {
        "move" => {
            let i = one()?;
            let (to, parent) = destination(s, a, i)?;
            s.doc.state_mut().move_block(i, to, parent);
        }
        "duplicate" => {
            let twin = a.str("name")?;
            if twin.is_some() {
                one()?;
            }
            for id in &ids {
                let d = s.doc.state_mut();
                let copied = d.index_of(*id).and_then(|i| d.duplicate_layer(i));
                let copied = copied.ok_or_else(|| anyhow!("{name:?} could not be copied"))?;
                if let Some(twin) = twin {
                    let twin = s.fresh_name(twin);
                    let d = s.doc.state_mut();
                    if let Some(i) = d.index_of(copied) {
                        d.layers[i].props.name = twin;
                    }
                }
            }
        }
        "delete" => {
            layers.iter().try_for_each(|&i| locked(s, i))?;
            let d = s.doc.state_mut();
            for id in &ids {
                // (one inside a group that went before it is gone already)
                let Some(i) = d.index_of(*id) else { continue };
                if d.remove_layer(i).is_none() {
                    bail!("a document keeps one layer at least: add another first, or use action \"clear\"");
                }
            }
        }
        "group" => {
            let called = a.str("name")?.map(|n| s.fresh_name(n));
            let d = s.doc.state_mut();
            d.group_layers(&ids).ok_or_else(|| anyhow!("there is nothing to group"))?;
            if let Some(n) = called {
                d.active_layer_mut().props.name = n;
            }
        }
        "ungroup" => {
            let i = one()?;
            if !s.doc.state_mut().ungroup(i) {
                bail!("{name:?} is not a group");
            }
        }
        "merge_down" => {
            let i = one()?;
            let d = s.state();
            if !d.layers[i].is_group() {
                let Some(below) = d.sibling_below(i) else { bail!("{name:?} has no layer below it to merge into") };
                if d.layers[below].is_adjustment() {
                    bail!("the layer below {name:?} is an adjustment layer, which has no pixels to merge into");
                }
                locked(s, below)?;
            }
            locked(s, i)?;
            if !s.doc.state_mut().merge_down(i) {
                bail!("{name:?} could not be merged down");
            }
        }
        "merge_visible" => s.doc.state_mut().merge_visible(),
        "flatten" => s.doc.state_mut().flatten(),
        "rasterize" => {
            let d = s.doc.state_mut();
            for &i in &layers {
                let done = qsketch_core::vector::rasterize(d, i)
                    || qsketch_core::text::rasterize(d, i)
                    || qsketch_core::smart::rasterize(d, i);
                if !done {
                    bail!("{:?} is pixels already (merge_down makes one layer of a group)", d.layers[i].name());
                }
            }
        }
        _ => {
            let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
            can_clear(s, &layers)?;
            s.each_cel(&layers, &frames, |d, i| {
                ops::clear(d, i);
                Ok(())
            })?;
        }
    }
    let order: Vec<String> = (0..s.state().layers.len()).rev().map(|i| layer_line(s, i)).collect();
    let step = action.replace('_', " ");
    Ok(Reply::edit(format!("Layers: {step}"), format!("Done ({step}). The layers, top first:\n{}", order.join("\n"))))
}

// ---- drawing

/// The pixels a call names, by place, from rows of letters.
fn from_rows(s: &mut Session, a: &Args, out: &mut HashMap<(i32, i32), Rgba8>) -> Result<()> {
    let rows: Vec<&str> = match a.need("rows")? {
        Value::String(t) => t.lines().collect(),
        Value::Array(list) => list
            .iter()
            .map(|r| r.as_str().ok_or_else(|| anyhow!("\"rows\" is a list of strings, a letter a pixel, not {r}")))
            .collect::<Result<_>>()?,
        other => bail!("\"rows\" is a list of strings, a letter a pixel, not {other}"),
    };
    let mut key: BTreeMap<char, Rgba8> = BTreeMap::new();
    if let Some(v) = a.get("key") {
        let map = v.as_object().ok_or_else(|| anyhow!("\"key\" is {{\"LETTER\": COLOR, ...}}"))?;
        for (k, v) in map {
            let mut chars = k.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                bail!("each letter of \"key\" is one character, not {k:?}");
            };
            key.insert(c, s.color(v)?);
        }
    }
    let [left, top] = a.point("at")?.unwrap_or([0, 0]);
    for (y, row) in rows.iter().enumerate() {
        for (x, c) in row.chars().enumerate() {
            let color = match key.get(&c) {
                Some(color) => *color,
                None if c == '.' || c == ' ' => continue,
                None if c == '_' => Rgba8::TRANSPARENT,
                None => match letter_index(c).and_then(|i| s.state().palette.colors.get(i)) {
                    Some(color) => *color,
                    None => {
                        let have = match s.state().palette.len() {
                            0 => "the document has no palette".to_string(),
                            n => format!("the palette's letters are a to {}", letter(n.min(52) - 1).unwrap_or('Z')),
                        };
                        bail!(
                            "row {y} has {c:?} at column {x}, and nothing says what color that is: {have}, and \"key\" can name others ('.' leaves a pixel as it is, '_' clears it)"
                        );
                    }
                },
            };
            out.insert((left + x as i32, top + y as i32), color);
        }
    }
    Ok(())
}

fn draw_pixels(s: &mut Session, a: &Args) -> Result<Reply> {
    let mut pixels: HashMap<(i32, i32), Rgba8> = HashMap::new();
    if a.get("rows").is_some() {
        from_rows(s, a, &mut pixels)?;
    }
    if let Some(v) = a.get("pixels") {
        let bad = || anyhow!("\"pixels\" is a list of [x, y] (drawn in \"color\") or [x, y, COLOR]");
        let color = a.color(s, "color")?;
        for p in v.as_array().ok_or_else(bad)? {
            let p = p.as_array().filter(|p| p.len() == 2 || p.len() == 3).ok_or_else(bad)?;
            let [x, y] = wholes::<2>(&json!(p[..2])).ok_or_else(bad)?;
            let c = match p.get(2) {
                Some(c) => s.color(c)?,
                None => color
                    .ok_or_else(|| anyhow!("\"color\" says what color [{x}, {y}] is, or write it [{x}, {y}, COLOR]"))?,
            };
            pixels.insert((x, y), c);
        }
    }
    if pixels.is_empty() {
        bail!("nothing to draw: give \"rows\" (strings, a letter a pixel) or \"pixels\" ([[x, y], ...]), with at least one pixel in them");
    }
    let layers = paintable_layers(s, a)?;
    let frames = frames_arg(s, a)?;
    if pixels.values().any(|c| c.a == 0) {
        can_clear(s, &layers)?;
    }
    let mirror = a.word("mirror", &MIRRORS)?;
    let (w, h) = (s.state().width, s.state().height);
    let canvas = s.state().rect();
    let off = pixels.keys().filter(|p| !canvas.contains(p.0, p.1)).count();
    if off == pixels.len() {
        bail!("all {} would fall outside the canvas, which is {w} x {h}", count(off, "pixel"));
    }
    if off > 0 {
        s.notes.push(format!("{} of them fell outside the canvas, which is {w} x {h}", count(off, "pixel")));
    }
    let mut by_color: BTreeMap<[u8; 4], Vec<(i32, i32)>> = BTreeMap::new();
    for (at, c) in &pixels {
        by_color.entry(c.to_array()).or_default().push(*at);
    }
    let masks: Vec<(Rgba8, Mask)> = by_color
        .into_iter()
        .map(|(c, at)| {
            let mut m = Mask::new(w, h);
            for (x, y) in at {
                m.set(x, y, 255);
                m.expand_bounds(IRect::new(x, y, 1, 1));
            }
            (Rgba8::from_array(c), mirrored(m, mirror))
        })
        .collect();
    let done = s.each_cel(&layers, &frames, |d, i| {
        masks.iter().for_each(|(c, m)| put(d, i, m, *c));
        Ok(())
    })?;
    let drew = count(pixels.len() - off, "pixel");
    let colors = count(masks.len(), "color");
    let text = format!("Drew {drew} in {colors}{}.\n{}", cels_said(done, layers.len()), describe_all(s, &layers));
    Ok(Reply::edit("Draw Pixels", text))
}

const SHAPES: [&str; 6] = ["line", "polyline", "curve", "polygon", "rect", "ellipse"];

/// A mask of what `path` draws in the one way it is asked to.
fn path_mask(w: u32, h: u32, points: &[[i32; 2]], closed: bool, line: Option<u32>) -> Mask {
    let ink = Some(Rgba8::BLACK);
    let path = ShapePath {
        points: points.to_vec(),
        closed,
        fill: if line.is_none() { ink } else { None },
        stroke: line.and(ink),
        stroke_width: line.unwrap_or(1),
    };
    covered(&path.render(w, h))
}

/// The pixels of `r` that are at least half there.
fn covered(r: &Raster) -> Mask {
    let mut m = Mask::new(r.width(), r.height());
    if let Some(b) = r.bounds() {
        b.iter().filter(|&(x, y)| r.get_pixel(x, y).a >= 128).for_each(|(x, y)| m.set(x, y, 255));
        m.recompute_bounds();
    }
    m
}

fn draw_shape(s: &mut Session, a: &Args) -> Result<Reply> {
    a.need("shape")?;
    let kind = a.word("shape", &SHAPES)?;
    let (line, fill) = (a.color(s, "line")?, a.color(s, "fill")?);
    // (a smooth shape takes fractions, which `stroke::draw_smooth` reads for itself)
    let smooth = a.on("smooth")?;
    let thick = |key| if smooth { Ok(None) } else { a.whole(key, 1, 1024) };
    let width = thick("width")?.unwrap_or(1);
    let (w, h) = (s.state().width, s.state().height);
    let end = thick("end_width")?;
    if (end.is_some() || smooth && a.get("end_width").is_some()) && kind != "curve" {
        bail!("\"end_width\" is for a curve: a {kind} is as thick all along");
    }
    let open = matches!(kind, "line" | "polyline" | "curve");
    if open && fill.is_some() {
        bail!("a {kind} has no inside to fill: \"line\" is its color (a polygon has both)");
    }
    if line.is_none() && fill.is_none() {
        bail!(
            "give it a color: \"line\" for the line{}",
            if open { "" } else { " round it, \"fill\" for the inside, or both" }
        );
    }
    if smooth {
        return stroke::draw_smooth(s, a, kind, fill, line);
    }
    // what is covered inside, and by the line
    let (inside, edge) = if matches!(kind, "rect" | "ellipse") {
        let r = rect_arg(a, "rect")?.ok_or_else(|| anyhow!("a {kind} needs \"rect\", as [x, y, width, height]"))?;
        if a.get("points").is_some() {
            bail!("a {kind} is placed by \"rect\", not \"points\"");
        }
        if r.w.max(r.h) > 4 * SIDE_MOST as i32 {
            bail!("a {kind} of {} x {} is too large", r.w, r.h);
        }
        let spans = |filled| {
            let (outer, hole) = shape::shape_spans(r, kind == "ellipse", filled, width as i32);
            shape::mask_from_spans(w, h, &outer, &hole)
        };
        (spans(true), spans(false))
    } else {
        if a.get("rect").is_some() {
            bail!("a {kind} is placed by \"points\", not \"rect\"");
        }
        let points = points_arg(a, "points")?;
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
        let inside = if open { Mask::new(w, h) } else { path_mask(w, h, &points, true, None) };
        let line = match kind {
            "curve" => art::curve_mask(w, h, &points, width, end.unwrap_or(width)),
            _ => path_mask(w, h, &points, !open, Some(width)),
        };
        (inside, line)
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
        masks.iter().for_each(|(c, m)| put(d, i, m, *c));
        Ok(())
    })?;
    let at = masks.iter().fold(IRect::EMPTY, |r, (_, m)| if r.is_empty() { m.bounds() } else { r.union(&m.bounds()) });
    let text =
        format!("Drew a {kind}, {}{}.\n{}", rect_said(at), cels_said(done, layers.len()), describe_all(s, &layers));
    Ok(Reply::edit(format!("Draw {kind}"), text))
}

/// The document's picture as `bucket_fill` and the wand sample it.
fn composite(d: &DocState) -> Composite {
    let mut all = TileSet::for_size(d.width, d.height);
    all.insert_all();
    let mut c = Composite::new(d.width, d.height);
    c.styles.update(d, &mut all);
    c.update(d, &all);
    c
}

fn on_canvas(s: &Session, [x, y]: [i32; 2]) -> Result<(i32, i32)> {
    let d = s.state();
    if !d.rect().contains(x, y) {
        bail!("({x}, {y}) is outside the canvas, which is {} x {}", d.width, d.height);
    }
    Ok((x, y))
}

fn fill(s: &mut Session, a: &Args) -> Result<Reply> {
    let color = a.color(s, "color")?;
    let layers = paintable_layers(s, a)?;
    let frames = frames_arg(s, a)?;
    let tolerance = a.whole("tolerance", 0, 255)?.unwrap_or(0) as u8;
    if a.get("pattern").is_some() {
        if ["color", "at", "gradient"].iter().any(|k| a.get(k).is_some()) {
            bail!("a pattern has its own \"colors\", and fills the selection or the layer: leave out \"color\", \"at\" and \"gradient\"");
        }
        return art::fill_pattern(s, a, &layers, &frames);
    }
    if let Some(v) = a.get("gradient") {
        let g = v.as_object().ok_or_else(|| {
            anyhow!("\"gradient\" is {{\"from\": [x, y], \"to\": [x, y], \"colors\": [COLOR, COLOR]}}")
        })?;
        let known = ["from", "to", "colors", "kind", "style"];
        if let Some(k) = g.keys().find(|k| !known.contains(&k.as_str())) {
            bail!("a gradient has no {k:?}{}", crate::session::meant(k, &known));
        }
        if color.is_some() || a.get("at").is_some() {
            bail!("a gradient has its own \"colors\", and fills the selection or the layer: leave out \"color\" and \"at\"");
        }
        let g = Args { map: g, tool: "a gradient" };
        let (Some(from), Some(to)) = (g.point("from")?, g.point("to")?) else {
            bail!("a gradient needs \"from\" and \"to\"")
        };
        let stops = g.need("colors")?.as_array().ok_or_else(|| anyhow!("a gradient's \"colors\" is a list"))?;
        if !(2..=ops::MAX_GRADIENT_STOPS).contains(&stops.len()) {
            bail!("a gradient has 2 to {} colors, not {}", ops::MAX_GRADIENT_STOPS, stops.len());
        }
        let stops = stops.iter().map(|c| s.color(c)).collect::<Result<Vec<_>>>()?;
        let kind = match g.word("kind", &["linear", "radial"])? {
            "radial" => GradientKind::Radial,
            _ => GradientKind::Linear,
        };
        let style = g.word("style", &["smooth", "hard", "bayer2", "bayer4", "bayer8"])?;
        if style != "smooth" {
            return art::fill_banded(s, &layers, &frames, (from, to), &stops, kind == GradientKind::Radial, style);
        }
        // (from the middle of one pixel to the middle of the other)
        let middle = |[x, y]: [i32; 2]| Pt::new(x as f32 + 0.5, y as f32 + 0.5);
        let done = s.each_cel(&layers, &frames, |d, i| {
            ops::gradient_fill_stops(d, i, middle(from), middle(to), &stops, kind);
            Ok(())
        })?;
        let text = format!("Filled with a gradient{}.\n{}", cels_said(done, layers.len()), describe_all(s, &layers));
        return Ok(Reply::edit("Gradient", text));
    }
    let color = color.ok_or_else(|| anyhow!("fill needs a \"color\", or a \"gradient\""))?;
    if color.a == 0 {
        can_clear(s, &layers)?;
    }
    let at = a.point("at")?.map(|p| on_canvas(s, p)).transpose()?;
    if at.is_none() && (a.get("contiguous").is_some() || a.get("tolerance").is_some() || a.get("sample").is_some()) {
        bail!("\"tolerance\", \"contiguous\" and \"sample\" go with \"at\", the pixel the fill spreads from");
    }
    let contiguous = a.flag("contiguous")?.unwrap_or(true);
    let all = a.word("sample", &["layer", "all"])? == "all";
    let mut empty = false;
    let done = s.each_cel(&layers, &frames, |d, i| {
        let filled = match at {
            Some(seed) => {
                let under = all.then(|| composite(d));
                ops::bucket_fill(d, i, seed, color, tolerance, contiguous, under.as_ref())
            }
            None => ops::fill(d, i, color),
        };
        d.layers[i].raster.prune_empty_tiles();
        empty |= filled.is_empty();
        Ok(())
    })?;
    if empty && at.is_some() {
        s.notes.push("the pixel it starts from is outside the selection, so some of it filled nothing".into());
    }
    let text =
        format!("Filled with {}{}.\n{}", color.to_hex(), cels_said(done, layers.len()), describe_all(s, &layers));
    Ok(Reply::edit("Fill", text))
}

// ---- the palette

/// Changes every pixel of every layer and frame that is one of `swaps`' first colors to its second. Answers how many
/// layers were passed over because they are locked or drawn from something else.
fn recolor(d: &mut DocState, swaps: &[(Rgba8, Rgba8)]) -> usize {
    let change = |r: &mut Raster| {
        for ty in 0..r.tiles_y() {
            for tx in 0..r.tiles_x() {
                let swap = |p: &[u8]| {
                    swaps.iter().find(|(from, _)| p[3] > 0 && p[..3] == from.to_array()[..3]).map(|(_, to)| *to)
                };
                if !r.tile(tx, ty).is_some_and(|t| t.px.chunks_exact(4).any(|p| swap(p).is_some())) {
                    continue;
                }
                for p in r.tile_mut(tx, ty).px.chunks_exact_mut(4) {
                    if let Some(to) = swap(p) {
                        p[..3].copy_from_slice(&to.to_array()[..3]);
                        p[3] = (p[3] as u32 * to.a as u32 / 255) as u8;
                    }
                }
            }
        }
    };
    d.sync_cels();
    let mut passed = 0;
    for l in &mut d.layers {
        match l.props.kind {
            LayerKind::Raster | LayerKind::Tilemap if !l.locked() => {}
            LayerKind::Group | LayerKind::Adjustment => continue,
            _ => {
                passed += 1;
                continue;
            }
        }
        change(&mut l.raster);
        l.cels.iter_mut().filter(|c| c.link.is_none()).for_each(|c| change(&mut c.image));
    }
    d.load_cels();
    passed
}

/// The palette's place a color has now: its letter, its index or its value.
fn slot(s: &mut Session, v: &Value) -> Result<usize> {
    let n = s.state().palette.len();
    let by_place = match v {
        Value::Number(i) => i.as_u64().map(|i| i as usize),
        Value::String(t) => {
            let mut c = t.chars();
            match (c.next().and_then(letter_index), c.next()) {
                (Some(i), None) => Some(i),
                _ => t.parse().ok(),
            }
        }
        _ => None,
    };
    if let Some(i) = by_place {
        return if i < n { Ok(i) } else { Err(anyhow!("the palette has no color {v}: it has {}", count(n, "color"))) };
    }
    let c = s.color(v)?;
    s.state().palette.index_of(c).ok_or_else(|| anyhow!("{v} is not one of the palette's colors"))
}

fn set_palette(s: &mut Session, a: &Args) -> Result<Reply> {
    let starts: Vec<&str> = ["palette", "file", "from_image"].into_iter().filter(|k| a.get(k).is_some()).collect();
    if starts.len() > 1 {
        bail!("{} each make a whole palette: give one", starts.join(" and "));
    }
    let mut p = match starts.first() {
        Some(&"palette") => palette_from(s, a.need("palette")?)?,
        Some(&"file") => {
            let path = file_path(a, "file")?.unwrap_or_default();
            let ext = extension(&path);
            if !palette::LOAD_EXTENSIONS.contains(&ext.as_str()) {
                bail!("a palette is read from .{}, not .{ext}", palette::LOAD_EXTENSIONS.join(", ."));
            }
            palette::load(&path)?
        }
        Some(_) => {
            let most = a.whole("from_image", 1, palette::MAX_COLORS as u32)?.unwrap_or(16);
            let mut p = Palette::from_rgba("", &qsketch_core::composite::flatten(s.state()).to_rgba(), most as usize);
            if p.is_empty() {
                bail!("there is nothing drawn to take a palette from");
            }
            p.sort_by_luma();
            p
        }
        None => s.state().palette.clone(),
    };
    s.doc.state_mut().palette = p.clone();
    if let Some(v) = a.get("set") {
        let map = v.as_object().ok_or_else(|| anyhow!("\"set\" is {{\"a\": \"#rrggbb\", ...}}: a color there now (letter, index or value), and what it becomes"))?;
        let mut swaps = Vec::new();
        for (which, to) in map {
            let i = slot(s, &json!(which))?;
            // (the new color as it is written, not snapped to the palette it is to change)
            let locked = std::mem::take(&mut s.doc.state_mut().palette_lock);
            let to = s.color(to);
            s.doc.state_mut().palette_lock = locked;
            swaps.push((p.colors[i], to?));
            p.colors[i] = swaps[swaps.len() - 1].1;
        }
        if a.on("recolor")? {
            let passed = recolor(s.doc.state_mut(), &swaps);
            if passed > 0 {
                let which = count(passed, "layer");
                s.notes
                    .push(format!("{which} kept the old colors: locked, or drawn from a shape, text or smart object"));
            }
        }
    } else if a.get("recolor").is_some() {
        bail!("\"recolor\" goes with \"set\": the pixels of each color it changes change with it");
    }
    // (what is added is a color of its own, not the locked palette's nearest)
    let locked = std::mem::take(&mut s.doc.state_mut().palette_lock);
    let mut more = Vec::new();
    if let Some(v) = a.get("add") {
        let list = v.as_array().ok_or_else(|| anyhow!("\"add\" is a list of colors"))?;
        more = list.iter().map(|c| s.color(c)).collect::<Result<Vec<_>>>()?;
    }
    if let Some(v) = a.get("ramp") {
        let bad = || anyhow!("\"ramp\" is [COLOR, COLOR, HOW MANY], the two colors counted, 3 to 64");
        let [from, to, n] = v.as_array().ok_or_else(bad)?.as_slice() else { return Err(bad()) };
        let n = n.as_u64().filter(|n| (3..=64).contains(n)).ok_or_else(bad)?;
        more.extend(palette::ramp(s.color(from)?, s.color(to)?, n as usize));
    }
    s.doc.state_mut().palette_lock = locked;
    for c in more {
        p.add_unique(c).ok_or_else(|| anyhow!("a palette holds {} colors at most", palette::MAX_COLORS))?;
    }
    if let Some(v) = a.get("remove") {
        let list = v.as_array().ok_or_else(|| anyhow!("\"remove\" is a list of palette letters, indices or colors"))?;
        s.doc.state_mut().palette = p.clone();
        let gone = list.iter().map(|c| slot(s, c)).collect::<Result<HashSet<_>>>()?;
        let mut i = 0;
        p.colors.retain(|_| {
            i += 1;
            !gone.contains(&(i - 1))
        });
        s.notes.push("letters after a removed color have moved up".into());
    }
    match a.word("sort", &["none", "hue", "light"])? {
        "hue" => p.sort_by_hue(),
        "light" => p.sort_by_luma(),
        _ => {}
    }
    let lock = a.flag("locked")?;
    if lock == Some(true) && p.is_empty() {
        bail!("there is no palette to lock to: give it colors first");
    }
    let edits = a.map.keys().any(|k| k != "locked");
    s.doc.state_mut().palette = p;
    if let Some(on) = lock {
        s.doc.set_palette_lock(on);
    }
    let said = s.palette_lines();
    Ok(if edits { Reply::edit("Palette", said) } else { Reply::text(said) })
}

// ---- the selection

const SELECTS: [&str; 14] = [
    "all", "none", "invert", "rect", "ellipse", "polygon", "wand", "color", "layer", "grow", "shrink", "border",
    "feather", "part",
];

/// A selection of whole pixels: those covered by `least` or more. Core grows and shrinks one with a soft edge, whose
/// pixels just at the distance asked for are half covered (128): a grown selection keeps them and a shrunk one does not.
fn hard(soft: &Mask, least: u8) -> Mask {
    let mut m = Mask::new(soft.width(), soft.height());
    soft.bounds().iter().filter(|&(x, y)| soft.get(x, y) >= least).for_each(|(x, y)| m.set(x, y, 255));
    m.recompute_bounds();
    m
}

fn select(s: &mut Session, a: &Args) -> Result<Reply> {
    a.need("what")?;
    let what = a.word("what", &SELECTS)?;
    let (w, h) = (s.state().width, s.state().height);
    let old = s.state().selection.clone();
    let by = a.num("by")?.unwrap_or(1.0) as f32;
    if !(0.5..=1000.0).contains(&by) {
        bail!("\"by\" is from 0.5 to 1000 pixels, not {by}");
    }
    let changes = matches!(what, "invert" | "grow" | "shrink" | "border" | "feather");
    let from = || old.clone().ok_or_else(|| anyhow!("nothing is selected to {what}"));
    let all = a.word("sample", &["layer", "all"])? == "all";
    let tolerance = a.whole("tolerance", 0, 255)?.unwrap_or(0) as u8;
    let picture = |s: &Session| -> Result<Raster> {
        if all {
            return Ok(qsketch_core::composite::flatten(s.state()));
        }
        let l = &s.state().layers[s.layer(a, "layer")?];
        if !l.owns_pixels() {
            bail!("{:?} has no pixels of its own: name another layer, or \"sample\": \"all\"", l.name());
        }
        Ok(l.raster.clone())
    };
    let need_rect = || rect_arg(a, "rect")?.ok_or_else(|| anyhow!("{what} needs \"rect\", as [x, y, width, height]"));
    let new = match what {
        "none" => {
            s.doc.state_mut().selection = None;
            return Ok(Reply::edit("Deselect", "Nothing is selected: edits reach the whole layer."));
        }
        "all" => Mask::full(w, h),
        "invert" => from()?.invert(),
        "rect" => Mask::from_rect(w, h, need_rect()?.intersect(&s.state().rect())),
        "ellipse" => {
            let r = need_rect()?;
            if r.w.max(r.h) > 4 * SIDE_MOST as i32 {
                bail!("an ellipse of {} x {} is too large", r.w, r.h);
            }
            shape::mask_from_spans(w, h, &shape::ellipse_spans(r), &shape::Spans::default())
        }
        "polygon" => {
            let points = points_arg(a, "points")?;
            if points.len() < 3 {
                bail!("a polygon takes three points or more, not {}", points.len());
            }
            path_mask(w, h, &points, true, None)
        }
        "wand" => {
            let at = a.point("at")?.ok_or_else(|| anyhow!("wand needs \"at\", the pixel to start from"))?;
            let (seed, r) = (on_canvas(s, at)?, picture(s)?);
            let contiguous = a.flag("contiguous")?.unwrap_or(true);
            Mask::from_flood(w, h, seed, tolerance, contiguous, &|x, y| r.get_pixel(x, y))
        }
        "color" => {
            let c = a.color(s, "color")?.ok_or_else(|| anyhow!("color needs \"color\", the one to select"))?;
            let r = picture(s)?;
            let mut m = Mask::new(w, h);
            let like = |p: Rgba8| if c.a == 0 { p.a == 0 } else { p.a > 0 && p.max_channel_diff(c) <= tolerance };
            s.state().rect().iter().filter(|&(x, y)| like(r.get_pixel(x, y))).for_each(|(x, y)| m.set(x, y, 255));
            m.recompute_bounds();
            m
        }
        "layer" => {
            let r = picture(s)?;
            let mut m = Mask::new(w, h);
            for (x, y) in r.bounds().unwrap_or(IRect::EMPTY).iter() {
                m.set(x, y, r.get_pixel(x, y).a);
            }
            m.recompute_bounds();
            m
        }
        "grow" => hard(&from()?.expanded(by), 128),
        "shrink" => hard(&from()?.contracted(by), 129),
        "part" => model::part_mask(s, a, by)?,
        "border" => from()?.combine(&hard(&from()?.contracted(by), 129), SelectionOp::Subtract),
        _ => from()?.feathered(by),
    };
    let new = match (a.word("mode", &["replace", "add", "subtract", "intersect"])?, old) {
        ("replace", _) => new,
        (mode, _) if changes => bail!("{what} changes the selection there is: \"mode\": {mode:?} does not go with it"),
        ("add", Some(old)) => old.combine(&new, SelectionOp::Add),
        ("add", None) => new,
        ("subtract", Some(old)) => old.combine(&new, SelectionOp::Subtract),
        ("subtract", None) => new.invert(),
        (_, Some(old)) => old.combine(&new, SelectionOp::Intersect),
        (_, None) => new,
    };
    if new.is_empty() {
        bail!("that would select no pixels");
    }
    let (n, at) = (new.data().iter().filter(|&&v| v > 0).count(), new.bounds());
    s.doc.state_mut().selection = Some(Arc::new(new));
    let text = format!(
        "Selected {}, within {}. Edits reach only them, until select \"none\".",
        count(n, "pixel"),
        rect_said(at)
    );
    Ok(Reply::edit("Select", text))
}

// ---- moving and turning

const TRANSFORMS: [&str; 5] = ["move", "flip_h", "flip_v", "rotate", "scale"];

/// What a transform does to the piece of a layer inside a box, and where the piece goes.
enum Change {
    Move,
    Turn(ops::Orient),
    Warp(warp::Mesh, ResizeFilter),
    Size(u32, u32, ResizeFilter),
}

fn smooth_arg(a: &Args, plain: ResizeFilter) -> Result<ResizeFilter> {
    Ok(if a.on("smooth")? { ResizeFilter::Bilinear } else { plain })
}

fn transform(s: &mut Session, a: &Args) -> Result<Reply> {
    a.need("action")?;
    let action = a.word("action", &TRANSFORMS)?;
    let layers = paintable_layers(s, a)?;
    let frames = frames_arg(s, a)?;
    s.doc.state_mut().sync_cels();
    let selection = s.state().selection.clone();
    // the box it is about: the selection, or all that the layers hold in these frames
    let whole = s.state().rect();
    let held = || {
        let bounds = |(&i, &f): (&usize, &usize)| s.state().cel_image(i, f).and_then(Raster::full_bounds);
        layers.iter().flat_map(|i| frames.iter().map(move |f| (i, f))).filter_map(bounds).reduce(|a, b| a.union(&b))
    };
    let b = match (&selection, a.word("about", &["content", "canvas"])?) {
        (Some(m), "content") => m.bounds(),
        (_, "canvas") => held().map_or(whole, |h| h.union(&whole)),
        _ => held().ok_or_else(|| {
            anyhow!("there is nothing on {} to {action}", if layers.len() == 1 { "that layer" } else { "those layers" })
        })?,
    };
    // (about the canvas: turned round the canvas's middle, whatever hangs off it)
    let middle = if a.word("about", &["content", "canvas"])? == "canvas" { whole.center() } else { b.center() };
    let at_middle =
        |w: i32, h: i32| ((middle.x - w as f32 / 2.0).floor() as i32, (middle.y - h as f32 / 2.0).floor() as i32);
    let (change, mut origin) = match action {
        "move" => {
            if a.get("by").is_none() && a.get("to").is_none() {
                bail!("move needs \"by\", as [right, down], or \"to\", where its top left corner goes");
            }
            (Change::Move, (b.x, b.y))
        }
        // (mirrored about the middle: the box's far side comes to the near one)
        "flip_h" => (Change::Turn(ops::Orient::FlipH), ((2.0 * middle.x) as i32 - b.right(), b.y)),
        "flip_v" => (Change::Turn(ops::Orient::FlipV), (b.x, (2.0 * middle.y) as i32 - b.bottom())),
        "rotate" => {
            let angle = a.num("angle")?.ok_or_else(|| anyhow!("rotate needs an \"angle\", in degrees clockwise"))?;
            let angle = angle.rem_euclid(360.0);
            if angle % 90.0 == 0.0 {
                let times = (angle / 90.0) as u32;
                let (w, h) = if times % 2 == 1 { (b.h, b.w) } else { (b.w, b.h) };
                // (round the canvas's middle a box that is not on it goes round too)
                let (dx, dy) = (b.center().x - middle.x, b.center().y - middle.y);
                let (dx, dy) = match times {
                    1 => (-dy, dx),
                    2 => (-dx, -dy),
                    3 => (dy, -dx),
                    _ => (dx, dy),
                };
                let (x, y) = at_middle(w, h);
                (Change::Turn(ops::Orient::Rotate(times)), (x + dx.round() as i32, y + dy.round() as i32))
            } else {
                let (sin, cos) = (angle.to_radians().sin() as f32, angle.to_radians().cos() as f32);
                let (dx, dy) = (b.center().x - middle.x, b.center().y - middle.y);
                let center = Pt::new(middle.x + dx * cos - dy * sin, middle.y + dx * sin + dy * cos);
                let quad = warp::free_quad(center, (b.w as f32, b.h as f32), angle.to_radians() as f32);
                let mesh = warp::Mesh::from_quad(quad, 1, 1);
                let at = mesh.bounds();
                (Change::Warp(mesh, smooth_arg(a, ResizeFilter::RotSprite)?), (at.x, at.y))
            }
        }
        _ => {
            let [w, h] = match (a.get("factor"), a.wholes::<2>("size", "[width, height]")?) {
                (None, Some(size)) => size,
                (Some(f), None) => {
                    let two = crate::session::numbers(f).filter(|n| n.len() == 2);
                    let [fx, fy] =
                        two.map_or_else(|| a.num("factor").map(|n| [n.unwrap_or(1.0); 2]), |n| Ok([n[0], n[1]]))?;
                    if fx <= 0.0 || fy <= 0.0 {
                        bail!("\"factor\" is over 0 (transform flip_h and flip_v mirror)");
                    }
                    [(b.w as f64 * fx).round().max(1.0) as i32, (b.h as f64 * fy).round().max(1.0) as i32]
                }
                _ => bail!("scale needs a \"factor\" (2, or [2, 1]) or a \"size\", as [width, height]"),
            };
            let (w, h) = sized(w, h)?;
            (Change::Size(w, h, smooth_arg(a, ResizeFilter::Nearest)?), (b.x, b.y))
        }
    };
    let shift = match (a.point("to")?, a.point("by")?) {
        (Some(_), Some(_)) => bail!("\"to\" and \"by\" both say where it goes: give one"),
        (Some([x, y]), None) => (x - origin.0, y - origin.1),
        (None, Some([x, y])) => (x, y),
        (None, None) => (0, 0),
    };
    origin = (origin.0 + shift.0, origin.1 + shift.1);
    let far = IRect::new(-32_768, -32_768, 65_536, 65_536);
    // the piece changed, and where its corner lies
    let changed = |r: Raster| -> (Raster, (i32, i32)) {
        match &change {
            Change::Move => (r, origin),
            Change::Turn(o) => (o.apply_raster(&r), origin),
            Change::Size(w, h, f) => (r.resized(*w, *h, *f), origin),
            Change::Warp(mesh, f) => {
                let (r, at) = warp::warp_raster(&r, mesh, *f, far);
                (r, (at.x + shift.0, at.y + shift.1))
            }
        }
    };
    let masked = layers.iter().filter(|&&i| s.state().layers[i].mask.is_some()).count();
    if masked > 0 && selection.is_none() {
        s.notes.push(format!("the {} of these layers stayed where it was", if masked == 1 { "mask" } else { "masks" }));
    }
    let done = s.each_cel(&layers, &frames, |d, i| {
        let (piece, at) = match ops_lift(d, i, b) {
            Some(piece) => changed(piece),
            None => return Ok(()),
        };
        let floating = ops::Floating { raster: piece, origin: at, mask: None };
        d.layers[i].raster = ops::drop_floating(&d.layers[i].raster, &floating, 0, 0);
        Ok(())
    })?;
    // the selection goes with its pixels
    if let Some(m) = &selection {
        let (w, h) = (whole.w as u32, whole.h as u32);
        let own = m.with_canvas_size(b.w as u32, b.h as u32, -b.x, -b.y);
        let place = |m: Mask| m.with_canvas_size(w, h, origin.0, origin.1);
        let moved = match &change {
            Change::Move => place(own),
            Change::Turn(o) => place(o.apply_mask(&own)),
            Change::Size(nw, nh, _) => place(own.resized(*nw, *nh)),
            Change::Warp(mesh, _) => {
                let mut mesh = mesh.clone();
                mesh.translate(shift.0 as f32, shift.1 as f32);
                warp::warp_mask(&own, &mesh, w, h).sharpened()
            }
        };
        s.doc.state_mut().selection = (!moved.is_empty()).then(|| Arc::new(moved));
    }
    let off = |&i: &usize| s.state().layers[i].raster.has_outside();
    if layers.iter().any(off) {
        s.notes.push("some of it is off the canvas now; those pixels are kept, and moving it back shows them".into());
    }
    let text = format!("Done ({action}){}.\n{}", cels_said(done, layers.len()), describe_all(s, &layers));
    Ok(Reply::edit(format!("Transform: {}", action.replace('_', " ")), text))
}

/// Takes the selected pixels off layer `i`, or all it holds, those off the canvas with them: a picture the size of `b`.
fn ops_lift(d: &mut DocState, i: usize, b: IRect) -> Option<Raster> {
    if d.selection.is_some() {
        let f = ops::lift(d, i)?;
        let mut piece = Raster::new(b.w as u32, b.h as u32);
        piece.blit(&f.raster, f.origin.0 - b.x, f.origin.1 - b.y, false);
        return Some(piece);
    }
    let r = &mut d.layers[i].raster;
    r.full_bounds()?;
    let piece = r.crop(b);
    *r = Raster::new(r.width(), r.height());
    Some(piece)
}

const CANVAS: [&str; 7] = ["crop", "trim", "resize", "scale", "flip_h", "flip_v", "rotate"];

fn canvas(s: &mut Session, a: &Args) -> Result<Reply> {
    a.need("action")?;
    let action = a.word("action", &CANVAS)?;
    let size = a.wholes::<2>("size", "[width, height]")?;
    let need_size = || size.ok_or_else(|| anyhow!("{action} needs a \"size\", as [width, height]"));
    let detached = |l: &&Layer| matches!(l.props.kind, LayerKind::Tilemap | LayerKind::Shape | LayerKind::Text);
    let plain = list_said(s.state().layers.iter().filter(detached).map(|l| format!("{:?}", l.name())));
    let d = s.doc.state_mut();
    match action {
        "crop" => {
            let r = match (rect_arg(a, "rect")?, &d.selection) {
                (Some(r), _) => r,
                (None, Some(m)) => m.bounds(),
                (None, None) => bail!("crop needs \"rect\", as [x, y, width, height], or a selection"),
            };
            if r.intersect(&d.rect()).is_empty() {
                bail!("{} is outside the canvas, which is {} x {}", rect_said(r), d.width, d.height);
            }
            ops::crop(d, r);
        }
        "trim" => {
            d.sync_cels();
            let frames = (0..d.frame_count()).filter_map(|f| qsketch_core::anim::render_frame(d, f).bounds());
            let held = frames
                .reduce(|a, b| a.union(&b))
                .ok_or_else(|| anyhow!("the picture is empty: there is nothing to trim to"))?;
            ops::crop(d, held);
        }
        "resize" => {
            let [w, h] = need_size()?;
            let (w, h) = sized(w, h)?;
            let words =
                ["center", "top_left", "top", "top_right", "left", "right", "bottom_left", "bottom", "bottom_right"];
            let named = |x: &Anchor, w: &str| format!("{x:?}").to_lowercase() == w.replace('_', "");
            let anchor = a.word("anchor", &words)?;
            let anchor = Anchor::ALL.into_iter().find(|x| named(x, anchor)).unwrap_or_default();
            ops::resize_canvas(d, w, h, anchor);
        }
        "scale" => {
            let [w, h] = match a.num("factor")? {
                Some(f) if f > 0.0 && size.is_none() => {
                    [(d.width as f64 * f).round().max(1.0) as i32, (d.height as f64 * f).round().max(1.0) as i32]
                }
                Some(_) => bail!("\"factor\" is over 0, and goes without \"size\""),
                None => size.ok_or_else(|| anyhow!("scale needs a \"factor\", or a \"size\", as [width, height]"))?,
            };
            let (w, h) = sized(w, h)?;
            ops::resize_image(d, w, h, smooth_arg(a, ResizeFilter::Nearest)?);
        }
        "flip_h" => ops::flip_horizontal(d),
        "flip_v" => ops::flip_vertical(d),
        _ => {
            let angle =
                a.num("angle")?.ok_or_else(|| anyhow!("rotate needs an \"angle\": 90, 180 or 270, clockwise"))?;
            if angle.rem_euclid(90.0) != 0.0 {
                bail!("the canvas turns by 90, 180 or 270 degrees, not {angle}: transform rotates what is on a layer by any");
            }
            ops::rotate_canvas(d, (angle.rem_euclid(360.0) / 90.0) as u32);
        }
    }
    if plain != "none" {
        s.notes.push(format!("made plain pixel layers, since their grid, points or text cannot follow this: {plain}"));
    }
    let text = format!("Done ({action}). The canvas is {} x {}.", s.state().width, s.state().height);
    Ok(Reply::edit(format!("Canvas: {}", action.replace('_', " ")), text))
}

/// Runs `chosen` on layer `i`; answers whether an outline was cut short by the canvas's edge.
fn run_filter(d: &mut DocState, i: usize, chosen: &Chosen) -> bool {
    match chosen {
        Chosen::Core(f) => {
            qsketch_core::filter::apply_filter(d, i, f);
        }
        Chosen::PixelOutline { color, corners, inside, selective } => {
            let m = filters::outline_mask(&d.layers[i].raster, *corners, *inside);
            let edge = d.layers[i].raster.bounds().unwrap_or(IRect::EMPTY);
            let cut = !inside && !edge.is_empty() && edge.expand(1).intersect(&d.rect()) != edge.expand(1);
            if *selective {
                art::outline_softly(d, i, &m, *color);
            } else {
                put(d, i, &m, *color);
            }
            return cut;
        }
        Chosen::MendSeam(m) => seamless::mend(d, i, m),
    }
    false
}

fn apply_filter(s: &mut Session, a: &Args) -> Result<Reply> {
    let id = a.str("filter")?.unwrap_or("").to_lowercase();
    let empty = serde_json::Map::new();
    let settings = match a.get("settings") {
        None => &empty,
        Some(v) => v.as_object().ok_or_else(|| anyhow!("\"settings\" is {{\"name\": value, ...}}, not {v}"))?,
    };
    let chosen = filters::choose(s, &id, settings)?;
    let pad = if a.on("wrap")? { Some(seamless::reach(&id, &chosen)?) } else { None };
    let (layers, frames) = (paintable_layers(s, a)?, frames_arg(s, a)?);
    let mut cut = false;
    let done = s.each_cel(&layers, &frames, |d, i| {
        match pad {
            // (nothing is cut at an edge the line goes round)
            Some(pad) => {
                seamless::wrapped(d, i, pad, |big| run_filter(big, 0, &chosen));
            }
            None => cut |= run_filter(d, i, &chosen),
        }
        Ok(())
    })?;
    if cut {
        s.notes.push(
            "the picture reaches the canvas's edge, so the line is cut there: canvas action resize makes room".into(),
        );
    }
    let text = format!("Applied {id}{}.\n{}", cels_said(done, layers.len()), describe_all(s, &layers));
    Ok(Reply::edit(format!("Filter: {}", id.replace('_', " ")), text))
}

// ---- frames

const FRAMES: [&str; 11] =
    ["show", "add", "delete", "move", "reverse", "duration", "tag", "untag", "link", "unlink", "clear"];

fn frames(s: &mut Session, a: &Args) -> Result<Reply> {
    let action = a.word("action", &FRAMES)?;
    let which = frames_arg(s, a)?;
    let n = s.state().frame_count();
    let mut step = Some(format!("Frames: {action}"));
    match action {
        "show" => {
            s.doc.set_frame(one_frame(s, a)?);
            step = None;
        }
        "add" => {
            let many = a.whole("count", 1, 1000)?.unwrap_or(1) as usize;
            if n + many > 10_000 {
                bail!("{} is too many", count(n + many, "frame"));
            }
            // (after the last of the frames named, a copy of it)
            let after = which.iter().copied().max().unwrap_or(n - 1);
            let copy = a.flag("copy")?.unwrap_or(true);
            let ms = a.whole("ms", 1, 65_535)?;
            let d = s.doc.state_mut();
            for k in 0..many {
                let at = d.insert_frame(after + 1 + k, if copy { NewFrame::Duplicate(after) } else { NewFrame::Empty });
                if let Some(ms) = ms {
                    d.set_frame_duration(at, ms);
                }
            }
        }
        "delete" => {
            if which.iter().collect::<HashSet<_>>().len() >= n {
                bail!("a document keeps one frame at least");
            }
            s.doc.state_mut().remove_frames(&which);
        }
        "move" => {
            let to = a.whole("to", 1, n as u32)?.ok_or_else(|| anyhow!("move needs \"to\", the frame's new number"))?;
            s.doc.state_mut().move_frames(&which, to as usize - 1);
        }
        "reverse" => {
            let (from, to) = match (a.get("frame"), which.iter().min(), which.iter().max()) {
                (Some(_), Some(&from), Some(&to)) => (from, to),
                _ => (0, n - 1),
            };
            if from == to {
                bail!("one frame has no order to reverse: \"frame\" names several, or a tag");
            }
            s.doc.state_mut().reverse_frames(from, to);
        }
        "duration" => {
            let ms = a.whole("ms", 1, 65_535)?.ok_or_else(|| anyhow!("duration needs \"ms\", in milliseconds"))?;
            which.iter().for_each(|&f| s.doc.state_mut().set_frame_duration(f, ms));
        }
        "tag" => {
            let name = a.str("name")?.ok_or_else(|| anyhow!("a tag has a \"name\""))?;
            let (from, to) = (which.iter().min().copied().unwrap_or(0), which.iter().max().copied().unwrap_or(0));
            let words: Vec<&'static str> = TagDirection::ALL.iter().map(|d| d.json_name()).collect();
            let word = a.word("direction", &words)?;
            let d = s.doc.state_mut();
            d.tags.retain(|t| t.name != name);
            let i = d.add_tag(name, from, to);
            d.tags[i].direction = TagDirection::ALL.into_iter().find(|t| t.json_name() == word).unwrap_or_default();
        }
        "untag" => {
            let name = a.str("name")?.ok_or_else(|| anyhow!("untag needs the tag's \"name\""))?;
            let tags = &mut s.doc.state_mut().tags;
            let had = tags.len();
            tags.retain(|t| t.name != name);
            if tags.len() == had {
                bail!(
                    "no tag is called {name:?}; the tags are: {}",
                    list_said(tags.iter().map(|t| format!("{:?}", t.name)))
                );
            }
        }
        _ => {
            let layers = paintable_layers(s, a)?;
            if let Some(&i) = layers.iter().find(|&&i| !s.state().layers[i].animated()) {
                bail!("{:?} is the same in every frame", s.state().layers[i].name());
            }
            if action == "link" && which.len() < 2 {
                bail!("link takes two frames or more, which then share the first one's picture");
            }
            let d = s.doc.state_mut();
            for i in layers {
                match action {
                    "link" => d.link_cels(i, &which),
                    "unlink" => which.iter().for_each(|&f| d.unlink_cel(i, f)),
                    _ => which.iter().for_each(|&f| d.clear_cel(i, f)),
                }
            }
        }
    }
    let d = s.state();
    let ms: Vec<String> = (0..d.frame_count()).map(|f| d.frame_duration(f).to_string()).collect();
    let mut text =
        format!("{}, showing frame {}. Milliseconds: {}", count(ms.len(), "frame"), d.frame + 1, ms.join(", "));
    for t in &d.tags {
        text += &format!(
            "\nTag {:?}: frames {} to {}, {}",
            t.name,
            t.from + 1,
            t.to + 1,
            t.direction.label().to_lowercase()
        );
    }
    for l in d.layers.iter().filter(|l| l.cels.iter().any(|c| c.link.is_some())) {
        let linked = l.cels.iter().enumerate().filter_map(|(f, c)| c.link.map(|to| format!("{} to {}", f + 1, to + 1)));
        text += &format!("\n{:?} has linked frames: {}", l.name(), list_said(linked));
    }
    Ok(Reply { text, images: Vec::new(), step })
}

// ---- looking

/// The largest picture `render` answers with, on a side.
const PICTURE_MOST: u32 = 2048;

fn render(s: &mut Session, a: &Args) -> Result<Reply> {
    let mut d = s.state().clone();
    d.sync_cels();
    if a.get("layer").is_some() {
        d = alone(&d, s.layer(a, "layer")?);
        // (it is shown though it is hidden in the document)
        s.notes.clear();
    }
    let which = frames_arg(s, a)?;
    if model::wants_preview(a)? {
        return model::preview(s, a, &d, &which);
    }
    let region = match rect_arg(a, "region")? {
        Some(r) => r.intersect(&d.rect()),
        None => d.rect(),
    };
    if region.is_empty() {
        bail!("\"region\" is outside the canvas, which is {} x {}", d.width, d.height);
    }
    let tiled = a.on("tiled")?;
    let grid = match a.get("grid") {
        None | Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) => Some(8),
        Some(_) => a.whole("grid", 1, 4096)?,
    };
    if tiled && grid.is_some() {
        bail!("\"tiled\" shows the picture repeated, where a grid's coordinates mean nothing: leave one out");
    }
    let look = a.word("look", &["color", "silhouette", "gray"])?;
    let onion = a.on("onion")?;
    if onion && (tiled || which.len() > 1) {
        bail!(
            "\"onion\" shows one frame over the ones before and after it: name one \"frame\", and leave out \"tiled\""
        );
    }
    if onion && !d.is_animated() {
        bail!("\"onion\" shows the frames before and after, and there is only one frame");
    }
    let backdrop = match a.str("background")? {
        None | Some("checker") => Backdrop::Checker,
        Some(_) => match a.color(s, "background")? {
            Some(c) if c.a > 0 => Backdrop::Flat(c.with_alpha(255)),
            _ => Backdrop::Checker,
        },
    };
    if which.len() > 100 {
        bail!("{} are too many to look at in one picture: name some of them", count(which.len(), "frame"));
    }
    let repeat = if tiled { 3 } else { 1 };
    let (w, h) = (region.w as u32 * repeat, region.h as u32 * repeat);
    let (across, down) = anim_io::sheet_grid(anim_io::SheetLayout::Grid, 0, which.len());
    let several = which.len() > 1;
    let edge = if grid.is_some() { MARGIN } else { 0 };
    let (gap, head) = if several { (8, 14) } else { (0, 0) };
    let most = a.whole("size", 64, PICTURE_MOST)?.unwrap_or(768);
    let zoom = match a.whole("zoom", 1, 64)? {
        Some(z) => Zoom::Up(z),
        None => Zoom::fit(w * across, h * down, most),
    };
    let (cw, ch) = (zoom.size(w) + edge + gap, zoom.size(h) + edge + gap + head);
    let (pw, ph) = (cw * across, ch * down);
    // (room for the edges and gaps round a picture that itself fits)
    if pw.max(ph) > PICTURE_MOST + 512 {
        bail!(
            "that would be a picture of {pw} x {ph}, and {PICTURE_MOST} is the most: a smaller \"zoom\" or a \"region\" fits"
        );
    }
    let uv = model::uv_lines(s, a, region, (d.width, d.height), zoom)?;
    if uv.is_some() && tiled {
        bail!("\"uv\" goes on one picture of the canvas: leave out \"tiled\"");
    }
    let mut sheet = Sheet::new(pw, ph);
    for (k, &f) in which.iter().enumerate() {
        let (x, y) = (k as u32 % across * cw, k as u32 / across * ch);
        let flat = qsketch_core::anim::render_frame(&d, f);
        let mut shown = flat.crop(region);
        if look != "color" {
            art::plain(&mut shown, look == "silhouette");
        }
        if onion {
            let near = |g: usize| qsketch_core::anim::render_frame(&d, g).crop(region);
            let (before, after) = (f.checked_sub(1).map(near), (f + 1 < d.frame_count()).then(|| near(f + 1)));
            art::ghosts(&mut shown, before.as_ref(), after.as_ref());
        }
        if tiled {
            let one = shown;
            shown = Raster::new(w, h);
            for (tx, ty) in (0..3).flat_map(|x| (0..3).map(move |y| (x, y))) {
                shown.blit(&one, tx * region.w, ty * region.h, false);
            }
        }
        let (left, top) = (x + edge + gap / 2, y + edge + head + gap / 2);
        sheet.picture(&shown, left, top, zoom, backdrop);
        if several {
            sheet.number(f as u32 + 1, left as i32, y as i32 + 3);
        }
        if let (Zoom::Up(z), Some(every)) = (zoom, grid) {
            sheet.grid(region, left, top, z, every);
        }
        if let Some((lines, _)) = &uv {
            sheet.picture(lines, left, top, Zoom::Up(1), Backdrop::Flat(Rgba8::TRANSPARENT));
        }
        if let Zoom::Up(z) = zoom {
            if let Some(m) = d.selection.as_ref().filter(|_| a.on("selection").unwrap_or(false)) {
                sheet.selection(m, region, left, top, z);
            }
        }
    }
    let mut said = format!("{}, {}", rect_said(region), zoom.said());
    if several {
        said += &format!(", {} left to right and down, each numbered", count(which.len(), "frame"));
    } else if d.is_animated() {
        said += &format!(", frame {}", which[0] + 1);
    }
    if onion {
        said += ", the frame before in red and the one after in blue behind it";
    }
    match (grid, zoom) {
        (Some(_), Zoom::Down(_)) => s.notes.push("too small for a grid: \"region\" looks closer".into()),
        (Some(n), _) => said += &format!(", a line every {}, numbered along the edges", count(n as usize, "pixel")),
        _ => {}
    }
    if let Some((_, about)) = &uv {
        said += about;
    }
    Ok(Reply { text: said, images: vec![sheet.png()?], step: None })
}

/// The most pixels `read_pixels` writes out.
const READ_MOST: i64 = 16_384;

fn read_pixels(s: &mut Session, a: &Args) -> Result<Reply> {
    let f = one_frame(s, a)?;
    let mut d = s.state().clone();
    d.set_frame(f);
    let (picture, of) = if a.word("sample", &["layer", "all"])? == "all" {
        (qsketch_core::composite::flatten(&d), "The whole picture".to_string())
    } else {
        let l = &d.layers[s.layer(a, "layer")?];
        if !l.owns_pixels() {
            bail!("{:?} has no pixels of its own: name another layer, or \"sample\": \"all\"", l.name());
        }
        (l.raster.clone(), format!("{:?}", l.name()))
    };
    let r = match rect_arg(a, "region")? {
        Some(r) => r.intersect(&d.rect()),
        None => match picture.bounds() {
            Some(b) => b,
            None => return Ok(Reply::text(format!("{of} is empty."))),
        },
    };
    if r.is_empty() {
        bail!("\"region\" is outside the canvas, which is {} x {}", d.width, d.height);
    }
    if r.area() > READ_MOST {
        bail!(
            "{} is {} pixels, and {READ_MOST} is the most to read at once: give a smaller \"region\"",
            rect_said(r),
            r.area()
        );
    }
    // (a color of the palette by its letter; others by a mark no letter of the palette is)
    let taken = d.palette.len().min(52);
    let mut free = "0123456789@#$%&*+=?!<>/|~^-:;".chars().chain((taken..52).filter_map(letter));
    let mut marks: HashMap<[u8; 4], char> = HashMap::new();
    let mut key: BTreeMap<String, String> = BTreeMap::new();
    let mut rows = Vec::new();
    for y in r.y..r.bottom() {
        let mut row = String::new();
        for x in r.x..r.right() {
            let c = picture.get_pixel(x, y);
            if c.a == 0 {
                row.push('.');
                continue;
            }
            let mark = match marks.get(&c.to_array()) {
                Some(m) => *m,
                None => {
                    let own = d.palette.colors.iter().position(|p| *p == c).and_then(letter);
                    let Some(m) = own.or_else(|| free.next()) else {
                        bail!(
                            "there are more colors in {} than letters to write them by: give a smaller \"region\"",
                            rect_said(r)
                        );
                    };
                    if own.is_none() {
                        key.insert(m.to_string(), c.to_hex());
                    }
                    marks.insert(c.to_array(), m);
                    m
                }
            };
            row.push(mark);
        }
        rows.push(row);
    }
    let key = if key.is_empty() { String::new() } else { format!("\nkey: {}", json!(key)) };
    let text = format!(
        "{of}, {} (draw_pixels takes these rows back, with \"at\": [{}, {}]; '.' is see-through, other letters are the palette's):\n{}{key}",
        rect_said(r), r.x, r.y, rows.join("\n")
    );
    Ok(Reply::text(text))
}

// ---- going back, and many at once

fn history(s: &mut Session, a: &Args) -> Result<Reply> {
    let action = a.word("action", &["list", "undo", "redo", "checkpoint", "restore"])?;
    let named = || a.str("name")?.ok_or_else(|| anyhow!("{action} needs a \"name\", the checkpoint's"));
    match action {
        "undo" | "redo" => {
            let steps = a.whole("steps", 1, 1000)?.unwrap_or(1);
            let undo = action == "undo";
            let done = (0..steps).take_while(|_| if undo { s.doc.undo() } else { s.doc.redo() }).count();
            if done == 0 {
                bail!("there is nothing to {action}");
            }
            let word = if undo { "Undid" } else { "Redid" };
            Ok(Reply::text(format!("{word} {}.\n{}", count(done, "step"), scene_text(s))))
        }
        "checkpoint" => {
            let name = named()?.to_string();
            let said = format!(
                "Checkpoint {name:?} kept: action restore with that name comes back to the document as it is now."
            );
            let now = s.state().clone();
            s.checkpoints.insert(name, now);
            Ok(Reply::text(said))
        }
        "restore" => {
            let name = named()?;
            let Some(then) = s.checkpoints.get(name).cloned() else {
                let all = list_said(s.checkpoints.keys().map(|k| format!("{k:?}")));
                bail!("no checkpoint is called {name:?}; the checkpoints are: {all}");
            };
            s.doc.set_palette_lock(then.palette_lock);
            *s.doc.state_mut() = then;
            Ok(Reply::edit(
                format!("Restore {name}"),
                format!("Back at checkpoint {name:?} (one undo returns).\n{}", scene_text(s)),
            ))
        }
        _ => {
            let h = &s.doc.history;
            let from = h.len().saturating_sub(30);
            let line = |(i, e): (usize, &qsketch_core::HistoryEntry)| {
                format!("  {}{}", e.label, if i == h.cursor() { "  <- here" } else { "" })
            };
            let steps: Vec<String> = h.entries().iter().enumerate().skip(from).map(line).collect();
            let earlier = if from > 0 { format!("  ({from} earlier)\n") } else { String::new() };
            let kept = list_said(s.checkpoints.keys().map(|k| format!("{k:?}")));
            Ok(Reply::text(format!("Steps, oldest first:\n{earlier}{}\nCheckpoints: {kept}", steps.join("\n"))))
        }
    }
}

/// What `batch` does not take: what cannot be put back, and what puts back.
const NOT_IN_BATCH: [&str; 7] =
    ["batch", "history", "new_document", "open_document", "save_document", "export", "model"];

fn batch(s: &mut Session, a: &Args) -> Result<Reply> {
    let bad = || anyhow!("\"calls\" is a list, as [{{\"tool\": \"draw_shape\", \"arguments\": {{...}}}}, ...]");
    let calls = a.need("calls")?.as_array().filter(|c| !c.is_empty()).ok_or_else(bad)?;
    let mut reply = Reply::default();
    let mut lines = Vec::new();
    for (k, call) in calls.iter().enumerate() {
        let name = call.get("tool").and_then(Value::as_str).ok_or_else(bad)?;
        if NOT_IN_BATCH.contains(&name) {
            bail!("call {}: {name} is not for a batch: call it by itself", k + 1);
        }
        let arguments = call.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let one = s.run_tool(name, &arguments).with_context(|| {
            format!("call {} of {} ({name}) failed, so none of the batch was done", k + 1, calls.len())
        })?;
        lines.push(format!("{}. {name}: {}", k + 1, one.text));
        reply.images.extend(one.images);
        if one.step.is_some() {
            reply.step = Some(format!("Batch of {}", calls.len()));
        }
    }
    reply.text = lines.join("\n");
    Ok(reply)
}

// ---- the list

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "guide",
        about: "How to work with these tools: conventions, a working loop, recipes for sprites, tiles, palettes and animation, and every filter with its settings. Read it before a first picture.",
        schema: || schema(json!({"topic": text("One section only: conventions, workflow, recipes, quality, files, filters. Default: all but the filters.")}), &[]),
        run: guide,
    },
    Tool {
        name: "new_document",
        about: "Starts a new, empty document in place of the open one (which must be saved, or given up with \"discard\").",
        schema: || {
            schema(
                json!({
                    "size": ints_prop("The canvas, as [width, height] in pixels (1 to 16384 each)", 2),
                    "background": color_prop("Fill the first layer with this. Default: see-through"),
                    "palette": json!({"description": "The document's palette: a preset (\"PICO-8\", \"Sweetie 16\", \"DawnBringer 16\", \"DawnBringer 32\", \"Endesga 32\", \"Commodore 64\", \"CGA\", \"Game Boy\", \"Grayscale 4\", \"Grayscale 16\") or a list of colors. Its colors are then drawn by letter: a, b, c...", "anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]}),
                    "discard": yes("Give up unsaved changes to the open document."),
                }),
                &["size"],
            )
        },
        run: new_document,
    },
    Tool {
        name: "open_document",
        about: "Opens a file in place of the open document: .qsk, .ase, .aseprite, .psd, .sai2, or a picture (.png, .jpg, .webp, .bmp, .tga, .gif, .tiff; animated ones with their frames). With \"cell\", cuts a sprite sheet into frames.",
        schema: || {
            schema(
                json!({
                    "path": text("The file."),
                    "cell": ints_prop("Read the picture as a sprite sheet: one frame's [width, height]", 2),
                    "count": whole("With \"cell\": how many frames to take. Default: all.", 1),
                    "ms": whole("With \"cell\": how long each frame shows, in milliseconds. Default 100.", 1),
                    "discard": yes("Give up unsaved changes to the open document."),
                }),
                &["path"],
            )
        },
        run: open_document,
    },
    Tool {
        name: "model",
        about: "Attaches the 3D model (.glb) a texture is for, so that where its faces lie on the canvas, and how the paint looks on it, can be seen. Says what it holds, can open its own texture, and lets it go. Not part of the document: no undo step, and it stays when another document is opened.",
        schema: model::schema_of,
        run: model::run,
    },
    Tool {
        name: "save_document",
        about: "Saves the document with its layers, frames and palette: .qsk keeps everything; .ase, .aseprite and .psd say what they drop. For a flat picture, use export.",
        schema: || {
            schema(
                json!({
                    "path": text("Where to. Default: the file it was opened from or last saved to."),
                    "copy": yes("Write a copy (another format, a backup) and stay on the document's own file."),
                    "overwrite": yes("Write over a file this session neither opened nor wrote."),
                }),
                &[],
            )
        },
        run: save_document,
    },
    Tool {
        name: "export",
        about: "Writes a flat picture (.png, .jpg, .webp, .bmp, .tga, .tiff, .gif), an animation (.gif, .apng), every frame as its own .png, a sprite sheet with its JSON, a tileset cut on a grid with repeats left out (.png, .csv, .json), or the palette (.gpl, .hex, .pal, .act, .aco).",
        schema: || {
            schema(
                json!({
                    "path": text("Where to; the extension says the format."),
                    "kind": choice("What to write. auto (the default) goes by the extension: a .gif or .apng of an animated document is the animation, a palette's extension the palette, anything else one picture.", &EXPORTS),
                    "scale": whole("Enlarge by whole pixels, 1 to 16. Default 1.", 1),
                    "frame": {"description": "Which frames: a number (the first is 1), a list, \"all\", or a tag's name. Default: the one being shown for a picture or a tileset, all of them for an animation, frames or a sheet.", "anyOf": [{"type": "integer", "minimum": 1}, {"type": "string"}, {"type": "array", "items": {"type": "integer", "minimum": 1}}]},
                    "layer": only_prop(),
                    "layout": choice("A sheet's: grid (the default), horizontal or vertical.", &["grid", "horizontal", "vertical"]),
                    "columns": whole("A grid sheet's columns. Default: about square.", 1),
                    "padding": whole("A sheet's pixels between frames. Default 0.", 0),
                    "border": whole("A sheet's pixels round the whole. Default 0.", 0),
                    "json": yes("Whether a sheet has its .json (Aseprite's layout). Default true."),
                    "cell": ints_prop("A tileset's tile, as [width, height]", 2),
                    "repeat": yes("Whether an animation plays over and over. Default true."),
                    "overwrite": yes("Write over files this session did not write."),
                }),
                &["path"],
            )
        },
        run: export,
    },
    Tool {
        name: "scene",
        about: "Lists what the document holds: its size and file, every layer (id, name, where its pixels are, what is set on it), frames, tags, the selection, slices, and the palette with its letters.",
        schema: || schema(json!({}), &[]),
        run: scene,
    },
    Tool {
        name: "add_layer",
        about: "Adds a layer above the active one (or another) and makes it active: empty, holding a picture from a file, a group, or an adjustment layer.",
        schema: || {
            schema(
                props_schema(json!({
                    "name": text("What to call it."),
                    "above": layer_prop("Put it above this layer; a group takes it in, on top"),
                    "image": text("A picture file to fill it with."),
                    "at": ints_prop("Where the picture's top left corner goes, as [x, y]. Default [0, 0]", 2),
                    "group": yes("Make it a group, which holds other layers."),
                    "adjustment": looks::adjustment_prop("Make it an adjustment layer, which recolors everything below it (in its group) and can be changed later: {\"filter\": \"hue_saturation\", \"settings\": {\"hue\": 40}}. Its mask is the selection, or everything."),
                })),
                &[],
            )
        },
        run: add_layer,
    },
    Tool {
        name: "set_layer",
        about: "Sets a layer's name, opacity, blend mode, visibility, locks, effects (drop shadow, glows, stroke, color overlay) or adjustment, or makes it the active one; several layers at once by a list or a * in the name.",
        schema: || {
            schema(
                props_schema(json!({
                    "layers": layers_prop("Which"),
                    "name": text("A new name (one layer)."),
                    "adjustment": looks::adjustment_prop("Change an adjustment layer: \"settings\" given replace those, the others stay; \"filter\" swaps it for another."),
                    "effects": looks::effects_prop(),
                    "active": yes("Make it the active layer, which the drawing tools use when none is named."),
                })),
                &[],
            )
        },
        run: set_layer,
    },
    Tool {
        name: "arrange_layers",
        about: "Moves layers in the stack or into groups, copies, deletes, groups, merges, flattens, clears them, or turns a shape, text or smart layer into pixels.",
        schema: || {
            schema(
                json!({
                    "action": choice("move (with above, below, into or to), duplicate, delete, group, ungroup, merge_down (a group becomes one layer), merge_visible, flatten, rasterize, or clear (the selected pixels, or all).", &ARRANGE),
                    "layers": layers_prop("Which"),
                    "above": layer_prop("move: to just above this layer"),
                    "below": layer_prop("move: to just below this layer"),
                    "into": layer_prop("move: into this group, on top"),
                    "to": choice("move: to the top or the bottom of the group it is in.", &["top", "bottom"]),
                    "name": text("duplicate, group: what to call the new one."),
                    "frame": frame_prop("clear: which frames"),
                }),
                &["action"],
            )
        },
        run: arrange_layers,
    },
    Tool {
        name: "mask",
        about: "A layer's mask hides parts of it and leaves its pixels be: white shows, black hides, gray partly. Makes one, draws on it, shows it, inverts it, turns it off and on, applies it to the pixels, or removes it.",
        schema: || {
            schema(
                json!({
                    "action": choice("add (in place of any it has), paint (by \"calls\"), show (a picture of the mask), invert, off, on, apply (to the pixels) or remove.", &looks::MASKS),
                    "layer": layer_prop("Whose mask"),
                    "from": choice("add: show_all, hide_all, selection, or lightness (white where the source is white, black where black or see-through). Default: the selection when there is one, else show_all.", &looks::FROMS),
                    "source": layer_prop("add from lightness: the layer whose lightness to take, such as a noise layer (hide it afterwards)"),
                    "calls": {"description": "paint: drawing calls, as batch takes them, run on the mask in grays: [{\"tool\": \"fill\", \"arguments\": {\"gradient\": {...}}}]. Leave out \"layers\". See-through hides, as black does.", "type": "array", "items": {"type": "object", "properties": {"tool": {"type": "string"}, "arguments": {"type": "object"}}, "required": ["tool"]}},
                }),
                &["action"],
            )
        },
        run: looks::mask,
    },
    Tool {
        name: "draw_pixels",
        about: "Sets single pixels, exactly. \"rows\" draws a block as text, a letter a pixel: the palette's letters, or your own by \"key\"; '.' or a space leaves a pixel as it is, '_' clears it. \"pixels\" draws by coordinates. The best tool for sprites and small detail.",
        schema: || {
            schema(
                json!({
                    "rows": {"description": "The block, top row first, as [\"..aa..\", \".abba.\"].", "anyOf": [{"type": "array", "items": {"type": "string"}}, {"type": "string"}]},
                    "at": ints_prop("Where the block's top left pixel goes, as [x, y]. Default [0, 0]", 2),
                    "key": {"description": "What letters mean in these rows, as {\"x\": \"#ff0000\"}; it comes before the palette's letters.", "type": "object"},
                    "pixels": {"description": "Pixels by place: [[x, y], ...] in \"color\", or [[x, y, COLOR], ...].", "type": "array", "items": {"type": "array"}},
                    "color": color_prop("The color of \"pixels\" that name none"),
                    "mirror": mirror_prop(),
                    "layers": layers_prop("Where to draw"),
                    "frame": frame_prop("Which frames"),
                }),
                &[],
            )
        },
        run: draw_pixels,
    },
    Tool {
        name: "draw_shape",
        about: "Draws a line, a polyline, a smooth curve, a polygon, a rectangle or an ellipse: \"line\" is the color of the line (round it), \"fill\" of the inside. In whole pixels with hard edges (pixel art), or with \"smooth\" anti-aliased, at fractions of a pixel (textures, painted art). For brush work (soft, textured, fading paint) use stroke.",
        schema: || {
            stroke::draw_shape_schema(
                json!({
                    "shape": choice("What to draw.", &SHAPES),
                    "points": points_prop("line (two), polyline, curve (smooth through them all), polygon: the pixels it goes through, as [[x, y], ...], both ends drawn"),
                    "rect": ints_prop("rect, ellipse: the box it fills, as [x, y, width, height]", 4),
                    "line": color_prop("The line's color"),
                    "fill": color_prop("The inside's color"),
                    "width": whole("How thick the line is, in pixels. Default 1; a rect's and an ellipse's grows inward.", 1),
                    "end_width": whole("curve: how thick it is at its last point, thinning or swelling evenly: tails, hair, horns, blades. Default: as \"width\".", 1),
                    "mirror": mirror_prop(),
                    "layers": layers_prop("Where to draw"),
                    "frame": frame_prop("Which frames"),
                }),
            )
        },
        run: draw_shape,
    },
    Tool {
        name: "stroke",
        about: "Paints with the app's own brushes along a path, or many paths at once: soft, textured, tapering or scattered paint, or erasing, smudging and blurring, anti-aliased and at fractions of a pixel. For textures and painted art; for exact pixel art use draw_pixels and draw_shape, and draw_shape with \"smooth\" for soft edged solid shapes.",
        schema: stroke::stroke_schema,
        run: stroke::stroke,
    },
    Tool {
        name: "fill",
        about: "Fills with a color, a gradient or a pattern: from a pixel (\"at\", the paint bucket: the area of its color), or else the whole selection, or the whole layer. The color \"transparent\" clears.",
        schema: || {
            schema(
                json!({
                    "color": color_prop("What to fill with"),
                    "at": ints_prop("Spread from this pixel over the area of its color, as [x, y]", 2),
                    "tolerance": whole("With \"at\": how far a color may differ and still be filled, 0 to 255. Default 0.", 0),
                    "contiguous": yes("With \"at\": only the area joined to it (the default), or that color everywhere."),
                    "sample": choice("With \"at\": go by the layer's own pixels (the default) or by all layers together.", &["layer", "all"]),
                    "gradient": {"description": "In place of a color: {\"from\": [x, y], \"to\": [x, y], \"colors\": [2 to 8 colors], \"kind\": \"linear\" or \"radial\", \"style\": \"smooth\", or for only the colors given \"hard\" (bands), \"bayer2\", \"bayer4\", \"bayer8\" (dithered)}.", "type": "object"},
                    "pattern": {"description": "In place of a color, from the canvas's top left: {\"kind\": checker, stripes, bricks (colors: brick, mortar, lit top edge), dither (two colors mixed), noise (lumps, seamless) or scatter (lone pixels: grass, stars, grit), \"colors\": [...] (one color leaves the rest as it is), \"size\": number or [w, h] of a cell, brick or lump, \"direction\": stripes horizontal, vertical, diagonal, antidiagonal, \"amount\": 0 to 1, the share the first color covers (dither, noise of one color, scatter), \"seed\": a number}.", "type": "object"},
                    "layers": layers_prop("Which"),
                    "frame": frame_prop("Which frames"),
                }),
                &[],
            )
        },
        run: fill,
    },
    Tool {
        name: "shade",
        about: "Shades flat shapes that are drawn already, as though they had form: each separate piece gets a ramp of colors, dark to light, by where the light falls. \"round\" makes a disc a ball and a bar a pipe; \"bevel\" gives a flat block or tile a lit and a shadowed rim. Draw one part (or color) at a time, shade it, then mend by hand.",
        schema: || {
            schema(
                json!({
                    "form": choice("round (the default) or bevel.", &["round", "bevel"]),
                    "colors": {"description": "The ramp, darkest first, 2 to 8 colors; 3 or 4 suit small sprites. Left out: a shadow and a light are made for the color there is most of, and join the palette.", "type": "array", "items": {"anyOf": [{"type": "string"}, {"type": "integer"}]}},
                    "light": choice("Where the light comes from. Default top_left; keep it the same all over.", &art::LIGHTS),
                    "only": color_prop("Shade only the pixels of this color, so that an outline or an eye on the same layer stays"),
                    "style": choice("How the colors meet: hard (bands, the default) or an ordered dither (bayer2 is the coarsest), better on large shapes.", &art::STYLES),
                    "size": whole("bevel: how wide the rim is. Default 1.", 1),
                    "layers": layers_prop("Which"),
                    "frame": frame_prop("Which frames"),
                }),
                &[],
            )
        },
        run: art::shade,
    },
    Tool {
        name: "stamp",
        about: "Copies a piece of a layer to one place or many, flipped, turned by quarters or in other colors: a second leg, windows, leaves, tiles, a row of enemies. See-through pixels are not copied.",
        schema: || {
            schema(
                json!({
                    "region": ints_prop("What to copy, as [x, y, width, height]. Default: all that is on the layer", 4),
                    "from": layer_prop("The layer (or group) to copy from"),
                    "from_frame": whole("The frame to copy from. Default: the one being shown.", 1),
                    "at": {"description": "Where the copy's top left pixel goes, as [x, y], or a list of places.", "type": "array", "items": {}},
                    "flip": choice("Flip it first: h (left to right), v (top to bottom) or both.", &["none", "h", "v", "both"]),
                    "turn": {"description": "Then turn it clockwise.", "type": "integer", "enum": [0, 90, 180, 270]},
                    "swap": {"description": "Then change colors, as {\"b\": \"d\"}: each FROM color to its TO.", "type": "object"},
                    "layers": layers_prop("Where to draw the copies"),
                    "frame": frame_prop("Which frames"),
                }),
                &["at"],
            )
        },
        run: art::stamp,
    },
    Tool {
        name: "scatter",
        about: "Surface detail and wear in one call: many small marks placed from a seed. Chips and stains (\"blobs\"), \"scratches\", stitches or a broken line along a path (\"dashes\"), or copies of a piece of a layer (\"stamps\"). They go anywhere in the region, or gather toward its sides or a shape's rim. \"coats\" draws the same marks again, smaller or shifted: a chip's rim, primer, bare metal. Use it instead of many draw_shape calls.",
        schema: scatter::scatter_schema,
        run: scatter::scatter,
    },
    Tool {
        name: "ragged_edge",
        about: "A strip along an edge whose inner side wanders: paint rubbed off a panel's side, dirt up from a hem, and with color \"transparent\" a torn or frayed edge of cloth, with threads left hanging and deep tears. Along sides of a region, or along a path.",
        schema: scatter::ragged_edge_schema,
        run: scatter::ragged_edge,
    },
    Tool {
        name: "draw_text",
        about: "Writes text in a pixel font, crisp at its size: for signs, buttons, scores, title screens. \"medium\" letters are 7 pixels tall, \"small\" ones 5 (capitals only); \\n begins a line.",
        schema: || {
            schema(
                json!({
                    "text": text("What to write: English letters, digits and signs."),
                    "at": ints_prop("The top left pixel, or the top middle or top right one by \"align\", as [x, y]. Default [0, 0]", 2),
                    "color": color_prop("The letters' color"),
                    "font": choice("medium (the default) or small.", &["medium", "small"]),
                    "scale": whole("Every pixel of the font this many across. Default 1.", 1),
                    "align": choice("Which side \"at\" is. Default left.", &["left", "center", "right"]),
                    "spacing": whole("Pixels between letters. Default 1.", 0),
                    "outline": color_prop("A line one pixel wide round the letters"),
                    "shadow": color_prop("A shadow to the lower right"),
                    "layers": layers_prop("Where to draw"),
                    "frame": frame_prop("Which frames"),
                }),
                &["text", "color"],
            )
        },
        run: art::draw_text,
    },
    Tool {
        name: "check_art",
        about: "Goes over the picture and lists, with coordinates, what tends to go wrong in pixel art: lone pixels, pinholes, half see-through edges, corners that double a line, near misses in symmetry, colors too alike or not in the palette; over several frames, frames that repeat and what each covers. Changes nothing.",
        schema: || {
            schema(
                json!({
                    "region": ints_prop("Only this part, as [x, y, width, height]", 4),
                    "layer": only_prop(),
                    "frame": frame_prop("Which frames"),
                }),
                &[],
            )
        },
        run: art::check_art,
    },
    Tool {
        name: "set_palette",
        about: "Gives the document a palette, or changes the one it has; with nothing given, lists it. \"set\" with \"recolor\" changes a color everywhere it is drawn (a palette swap). \"locked\" keeps every later edit to the palette's colors.",
        schema: || {
            schema(
                json!({
                    "palette": {"description": "A whole palette: a preset's name (see new_document) or a list of colors.", "anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]},
                    "file": text("A whole palette from a file: .gpl, .hex, .pal, .act, .aco, .ase, or a picture's colors."),
                    "from_image": whole("A whole palette from what is drawn: this many colors at most.", 1),
                    "set": {"description": "Change colors: {\"a\": \"#rrggbb\"}, each named by its letter, index or value now.", "type": "object"},
                    "recolor": yes("With \"set\": change the pixels that wear those colors too, on every layer and frame."),
                    "add": {"description": "Colors to add at the end.", "type": "array", "items": {"type": "string"}},
                    "ramp": {"description": "Add a run of even steps between two colors: [COLOR, COLOR, HOW MANY].", "type": "array", "minItems": 3, "maxItems": 3},
                    "remove": {"description": "Colors to take out, by letter, index or value. Pixels keep them.", "type": "array"},
                    "sort": choice("Put the colors in order, by hue or dark to light. Letters go by place, so they change.", &["none", "hue", "light"]),
                    "locked": yes("Snap every edit from now on to the palette's nearest color."),
                }),
                &[],
            )
        },
        run: set_palette,
    },
    Tool {
        name: "select",
        about: "Selects pixels: every drawing tool, fill, transform and filter then reaches only them, until \"none\". By shape, by color, by what a layer holds; then grown, shrunk, bordered, feathered or inverted.",
        schema: || {
            schema(
                json!({
                    "what": choice("all, none, invert; rect, ellipse (with rect), polygon (with points); wand (the area round \"at\"), color (every pixel of it), layer (what it holds); grow, shrink, border (its outermost pixels), feather (a soft edge), each with by; part (where the faces of the attached model's part lie on the texture, with part).", &SELECTS),
                    "rect": ints_prop("rect, ellipse: [x, y, width, height]", 4),
                    "points": points_prop("polygon: [[x, y], ...]"),
                    "at": ints_prop("wand: the pixel it starts from, as [x, y]", 2),
                    "color": color_prop("color: which"),
                    "tolerance": whole("wand, color: how far a color may differ, 0 to 255. Default 0.", 0),
                    "contiguous": yes("wand: only the area joined to it (the default), or that color everywhere."),
                    "sample": choice("wand, color, layer: one layer's pixels (the default) or all layers together.", &["layer", "all"]),
                    "layer": layer_prop("wand, color, layer: whose pixels to go by"),
                    "by": number("grow, shrink, border, feather: how many pixels. Default 1. part: how many pixels past its faces' edges to reach, for the smaller mip levels, never onto another part's faces. Default none."),
                    "part": json!({"description": "part: the part's name (model lists them; * stands for anything) or a list of names.", "anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]}),
                    "mode": choice("What to do with the selection there is. Default replace.", &["replace", "add", "subtract", "intersect"]),
                }),
                &["what"],
            )
        },
        run: select,
    },
    Tool {
        name: "transform",
        about: "Moves, flips, rotates or scales what is on layers (the selected pixels, when some are), leaving the canvas as it is. Several layers, and frames, go together as one. Hard edges and no new colors, unless \"smooth\".",
        schema: || {
            schema(
                json!({
                    "action": choice("What to do.", &TRANSFORMS),
                    "by": ints_prop("Move it this far, as [right, down] (after a flip, turn or scale too)", 2),
                    "to": ints_prop("Or: put its top left corner here, as [x, y]", 2),
                    "angle": number("rotate: degrees clockwise, any."),
                    "factor": {"description": "scale: how many times as large: 2, or [across, down].", "anyOf": [{"type": "number"}, {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}]},
                    "size": ints_prop("scale: or its new [width, height]; its top left corner stays", 2),
                    "about": choice("What a flip or turn is about: the middle of its own pixels (the default) or of the canvas.", &["content", "canvas"]),
                    "smooth": yes("rotate, scale: blend colors, for painted art. Default false: whole pixels, for pixel art."),
                    "layers": layers_prop("Which"),
                    "frame": frame_prop("Which frames"),
                }),
                &["action"],
            )
        },
        run: transform,
    },
    Tool {
        name: "canvas",
        about: "Changes the whole document, every layer and frame: crops it, trims empty edges, makes the canvas larger or smaller, scales the picture, flips or turns it.",
        schema: || {
            schema(
                json!({
                    "action": choice("crop (to rect, or the selection), trim (to what is drawn), resize (the canvas, not the picture), scale (the picture), flip_h, flip_v, rotate.", &CANVAS),
                    "rect": ints_prop("crop: [x, y, width, height]", 4),
                    "size": ints_prop("resize, scale: the new [width, height]", 2),
                    "factor": number("scale: how many times as large."),
                    "anchor": choice("resize: where the picture stays. Default center.", &["center", "top_left", "top", "top_right", "left", "right", "bottom_left", "bottom", "bottom_right"]),
                    "angle": number("rotate: 90, 180 or 270, clockwise."),
                    "smooth": yes("scale: blend colors, for painted art. Default false: whole pixels."),
                }),
                &["action"],
            )
        },
        run: canvas,
    },
    Tool {
        name: "apply_filter",
        about: "Runs a filter on layers (the selected pixels, when some are): pixel_outline, replace_color, palettize (snap to the palette, with dither), hue_saturation, brightness_contrast, gradient_map, gaussian_blur, add_noise, offset and some fifty more. For seamless textures: \"wrap\": true keeps a blur or sharpen from making a seam, and mend_seam makes opposite sides meet. guide with topic \"filters\" lists each with its settings.",
        schema: || {
            schema(
                json!({
                    "filter": choice("Which.", &filters::ids()),
                    "settings": {"description": "Its settings, as {\"color\": \"#000000\"}; those left out stay as the guide shows them.", "type": "object"},
                    "wrap": yes("Seamless textures: the filter sees the canvas going on past each edge with the opposite side, so a picture that tiles still tiles. For blurs, sharpening, median, emboss and other filters that mix neighbors."),
                    "layers": layers_prop("Which"),
                    "frame": frame_prop("Which frames"),
                }),
                &["filter"],
            )
        },
        run: apply_filter,
    },
    Tool {
        name: "frames",
        about: "Works the animation's frames: show one (the drawing tools use the frame shown), add, delete, move, reverse, time, tag a run of them, and link a layer's frames so that they share one picture.",
        schema: || {
            schema(
                json!({
                    "action": choice("show, add (after \"frame\"), delete, move (to \"to\"), reverse, duration (\"ms\"), tag and untag (\"name\"), link, unlink, clear (a layer's picture in them).", &FRAMES),
                    "frame": frame_prop("Which"),
                    "copy": yes("add: begin as a copy of the frame before (the default), or empty."),
                    "count": whole("add: how many. Default 1.", 1),
                    "ms": whole("add, duration: how long a frame shows, in milliseconds.", 1),
                    "to": whole("move: the new number of the first of them.", 1),
                    "name": text("tag, untag: the tag's name. A tag of that name is replaced."),
                    "direction": choice("tag: how it plays. Default forward.", &TagDirection::ALL.map(|d| d.json_name())),
                    "layers": layers_prop("link, unlink, clear: whose pictures"),
                }),
                &["action"],
            )
        },
        run: frames,
    },
    Tool {
        name: "render",
        about: "Answers with a picture of the document to look at, enlarged by whole pixels, over a checkerboard where it is see-through. \"grid\" draws the pixel grid with coordinates along the edges. For a model's texture, \"uv\" draws its faces over the picture and \"view\": \"model\" shows it worn. Look often.",
        schema: || {
            schema(
                json!({
                    "zoom": whole("How many times to enlarge, 1 to 64. Default: as large as fits \"size\" (a large picture is shown smaller).", 1),
                    "size": whole("How long the picture's longer side may be, 64 to 2048. Default 768.", 64),
                    "grid": {"description": "true, or a number: strong lines every so many pixels (8 for true) with their coordinates, and faint ones round each pixel when large enough.", "anyOf": [{"type": "boolean"}, {"type": "integer", "minimum": 1}]},
                    "region": ints_prop("Only this part, as [x, y, width, height]", 4),
                    "frame": frame_prop("Which; several make a sheet, each numbered"),
                    "layer": only_prop(),
                    "background": text("What lies under see-through pixels: \"checker\" (the default) or a color."),
                    "tiled": yes("Show it three by three, to see whether a tile's edges meet."),
                    "look": choice("color (the default); silhouette, all of it black: does the shape read by itself? gray, by lightness: do its parts stand apart?", &["color", "silhouette", "gray"]),
                    "onion": yes("Show the frame before (red) and after (blue) faintly behind this one, to see what moves."),
                    "selection": yes("Show the selection's edge as a dashed line."),
                    "uv": {"description": "Draw the edges of the attached model's faces over the picture, where they lie on the texture (model attaches one): true for the parts it shows, or a part's name or a list of them (* stands for anything).", "anyOf": [{"type": "boolean"}, {"type": "string"}, {"type": "array", "items": {"type": "string"}}]},
                    "view": choice("canvas (the default); model: the attached model wearing the picture, all visible layers, lit. It takes yaw, pitch, magnify, part, size, frame, layer, look and background.", &["canvas", "model"]),
                    "yaw": number("view model: degrees round the model. 0 looks at its front (+Z), 90 from +X, 180 from behind. Default 35."),
                    "pitch": number("view model: degrees above the horizon, -90 to 90. Default 25."),
                    "magnify": number("view model: how much closer than the view that holds it all, 0.2 to 20. Default 1."),
                    "part": json!({"description": "view model: show only these parts, by name or a list of names (* stands for anything), and frame them. Default: those the file shows.", "anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]}),
                }),
                &[],
            )
        },
        run: render,
    },
    Tool {
        name: "read_pixels",
        about: "Writes pixels out as rows of letters, the same that draw_pixels takes: to know exactly what is there, and to change a block and draw it back.",
        schema: || {
            schema(
                json!({
                    "region": ints_prop("Which part, as [x, y, width, height]. Default: all that is drawn", 4),
                    "layer": layer_prop("Whose pixels"),
                    "sample": choice("One layer's pixels (the default) or all layers together.", &["layer", "all"]),
                    "frame": frame_prop("Which one"),
                }),
                &[],
            )
        },
        run: read_pixels,
    },
    Tool {
        name: "history",
        about: "Goes back and forth: undo and redo by steps, keep the document as it is under a name and come back to it, or list the steps. Every edit, and every batch, is one step.",
        schema: || {
            schema(
                json!({
                    "action": choice("Default list.", &["list", "undo", "redo", "checkpoint", "restore"]),
                    "steps": whole("undo, redo: how many. Default 1.", 1),
                    "name": text("checkpoint, restore: the checkpoint's name."),
                }),
                &[],
            )
        },
        run: history,
    },
    Tool {
        name: "batch",
        about: "Runs many calls as one step, all or none: when one fails, the document stays as it was. End it with a render. Not for new_document, open_document, model, save_document, export or history.",
        schema: || {
            schema(
                json!({
                    "calls": {"description": "The calls in order: [{\"tool\": \"draw_shape\", \"arguments\": {...}}, ...].", "type": "array", "items": {"type": "object", "properties": {"tool": {"type": "string"}, "arguments": {"type": "object"}}, "required": ["tool"]}},
                }),
                &["calls"],
            )
        },
        run: batch,
    },
];
