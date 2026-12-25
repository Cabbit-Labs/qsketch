//! What the server holds between calls: the document (with its undo history), named checkpoints, and which files it has
//! read or written. A tool that fails leaves the document as it was.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{anyhow, bail, Result};
use qsketch_core::{DocState, Document, LayerKind, Raster, Rgba8, TILE};
use serde_json::{Map, Value};

use crate::tools;

/// What a tool answers: what it did, in words, and pictures. `step` names the undo step when it changed the document.
#[derive(Default)]
pub struct Reply {
    pub text: String,
    pub images: Vec<Vec<u8>>,
    pub step: Option<String>,
}

impl Reply {
    /// Nothing was changed.
    pub fn text(text: impl Into<String>) -> Reply {
        Reply { text: text.into(), ..Reply::default() }
    }

    /// The document was changed: one undo step, called `step`.
    pub fn edit(step: impl Into<String>, text: impl Into<String>) -> Reply {
        Reply { text: text.into(), images: Vec::new(), step: Some(step.into()) }
    }
}

pub struct Session {
    pub doc: Document,
    pub checkpoints: BTreeMap<String, DocState>,
    /// The 3D model the picture is a texture for.
    pub(crate) attached: tools::model::Attached,
    /// The files this session read as its document or wrote, and when each was last changed then: those may be written
    /// over, while they stand as they were left.
    files: HashMap<PathBuf, Option<SystemTime>>,
    /// What a tool has to add to its answer (a name that was taken, a color snapped to the palette).
    pub notes: Vec<String>,
}

impl Default for Session {
    fn default() -> Session {
        Session {
            doc: Document::new(32, 32, None, "Untitled"),
            checkpoints: BTreeMap::new(),
            attached: Default::default(),
            files: HashMap::new(),
            notes: Vec::new(),
        }
    }
}

/// Colors by the names people call them (CSS's values).
const NAMED: [(&str, u32); 22] = [
    ("black", 0x000000),
    ("white", 0xffffff),
    ("gray", 0x808080),
    ("grey", 0x808080),
    ("silver", 0xc0c0c0),
    ("red", 0xff0000),
    ("maroon", 0x800000),
    ("orange", 0xffa500),
    ("gold", 0xffd700),
    ("yellow", 0xffff00),
    ("lime", 0x00ff00),
    ("green", 0x008000),
    ("teal", 0x008080),
    ("cyan", 0x00ffff),
    ("skyblue", 0x87ceeb),
    ("blue", 0x0000ff),
    ("navy", 0x000080),
    ("purple", 0x800080),
    ("magenta", 0xff00ff),
    ("pink", 0xffc0cb),
    ("brown", 0xa52a2a),
    ("tan", 0xd2b48c),
];

/// The letter a palette's color is drawn by: `a` to `z`, then `A` to `Z`; none past the 52nd.
pub fn letter(i: usize) -> Option<char> {
    match i {
        0..=25 => Some((b'a' + i as u8) as char),
        26..=51 => Some((b'A' + (i - 26) as u8) as char),
        _ => None,
    }
}

pub fn letter_index(c: char) -> Option<usize> {
    match c {
        'a'..='z' => Some(c as usize - 'a' as usize),
        'A'..='Z' => Some(c as usize - 'A' as usize + 26),
        _ => None,
    }
}

fn parse_hex(text: &str) -> Option<Rgba8> {
    let h = text.strip_prefix('#')?;
    h.bytes().all(|b| b.is_ascii_hexdigit()).then(|| Rgba8::from_hex(h))?
}

/// Whether `name` is what `pattern` asks for: the same, or with each `*` standing for anything.
pub fn matches(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let [first, middle @ .., last] = parts.as_slice() else { return pattern == name };
    let Some(mut rest) = name.strip_prefix(first).and_then(|r| r.strip_suffix(last)) else { return false };
    middle.iter().all(|m| match rest.find(m) {
        Some(at) => {
            rest = &rest[at + m.len()..];
            true
        }
        None => false,
    })
}

/// "1 pixel", "2 pixels".
pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Session {
    pub fn state(&self) -> &DocState {
        self.doc.state()
    }

    /// Runs tool `name`: all of it, or (when it fails) none of it.
    pub fn call(&mut self, name: &str, arguments: &Value) -> Result<Reply> {
        let before = self.state().clone();
        self.notes.clear();
        // (a panic in a filter's arithmetic must not take the server, and the document with it, down)
        let run = std::panic::AssertUnwindSafe(|| self.run_tool(name, arguments));
        let result = std::panic::catch_unwind(run)
            .unwrap_or_else(|_| Err(anyhow!("it hit a bug in qsketch with these arguments; try others")));
        match result {
            Ok(mut reply) => {
                if let Some(step) = reply.step.take() {
                    self.settle_size();
                    self.doc.commit(step);
                }
                for note in std::mem::take(&mut self.notes) {
                    reply.text += &format!("\nNote: {note}");
                }
                Ok(reply)
            }
            Err(e) => {
                self.doc.set_palette_lock(before.palette_lock);
                *self.doc.state_mut() = before;
                self.settle_size();
                Err(e.context(format!("{name} changed nothing")))
            }
        }
    }

    /// The document's own caches follow a canvas that changed size.
    fn settle_size(&mut self) {
        if (self.doc.composite.width(), self.doc.composite.height()) != (self.doc.width(), self.doc.height()) {
            self.doc.resized();
        }
    }

    /// Tool `name` run on the document as it is, its arguments checked first: no step taken, nothing put back (`call`
    /// does both; `batch` runs many).
    pub fn run_tool(&mut self, name: &str, arguments: &Value) -> Result<Reply> {
        let Some(tool) = tools::TOOLS.iter().find(|t| t.name == name) else {
            let names: Vec<&str> = tools::TOOLS.iter().map(|t| t.name).collect();
            bail!("no tool called {name:?}; the tools are: {}", names.join(", "));
        };
        let empty = Map::new();
        let map = match arguments {
            Value::Object(m) => m,
            Value::Null => &empty,
            _ => bail!("{name}'s arguments are an object, as {{\"name\": \"value\"}}"),
        };
        let schema = (tool.schema)();
        let known: Vec<&str> =
            schema["properties"].as_object().map(|p| p.keys().map(String::as_str).collect()).unwrap_or_default();
        if let Some(stray) = map.keys().find(|k| !known.contains(&k.as_str())) {
            bail!("{name} has no argument {stray:?}{}", meant(stray, &known));
        }
        for need in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if map.get(need).is_none_or(Value::is_null) {
                bail!("{name} needs {need:?}: {}", schema["properties"][need]["description"].as_str().unwrap_or(""));
            }
        }
        (tool.run)(self, &Args { map, tool: name })
    }

    // ---- files

    /// Refuses a file that is there already, unless this session read or wrote it and nothing has changed it since.
    pub fn may_write(&self, path: &Path, overwrite: bool) -> Result<()> {
        if overwrite || !path.exists() {
            return Ok(());
        }
        match self.files.get(path) {
            Some(then) if *then == modified(path) => Ok(()),
            Some(_) => bail!(
                "{} was changed by something else since this session last read or wrote it: \"overwrite\": true writes over it",
                path.display()
            ),
            None => bail!("{} is there already: \"overwrite\": true writes over it", path.display()),
        }
    }

    pub fn touched(&mut self, path: &Path) {
        self.files.insert(path.to_path_buf(), modified(path));
    }

    // ---- colors

    /// A color as an agent writes it: `#rgb`, `#rrggbb`, `#rrggbbaa`, a palette letter or index, a name, `transparent`.
    pub fn color(&mut self, v: &Value) -> Result<Rgba8> {
        let pal = &self.state().palette;
        let at = |i: usize| {
            pal.colors.get(i).copied().ok_or_else(|| match pal.len() {
                0 => anyhow!("{v} is a palette color, and the document has no palette yet (set_palette gives it one)"),
                n => anyhow!("{v} is not in the palette, which has {} (scene lists them)", count(n, "color")),
            })
        };
        let c = match v {
            Value::Number(n) => {
                return at(n.as_u64().ok_or_else(|| anyhow!("{v} is not a palette index"))? as usize);
            }
            Value::String(s) => {
                let s = s.trim();
                let low = s.to_lowercase();
                let mut chars = s.chars();
                if let Some(c) = parse_hex(s) {
                    c
                } else if low == "transparent" || low == "none" {
                    return Ok(Rgba8::TRANSPARENT);
                } else if let Some((_, c)) = NAMED.iter().find(|(n, _)| *n == low) {
                    Rgba8::rgb((c >> 16) as u8, (c >> 8) as u8, *c as u8)
                } else if let Ok(i) = s.parse::<usize>() {
                    return at(i);
                } else if let (Some(i), None) = (chars.next().and_then(letter_index), chars.next()) {
                    return at(i);
                } else {
                    let names: Vec<&str> = NAMED.iter().map(|(n, _)| *n).collect();
                    bail!(
                        "{v} is not a color. Write \"#rrggbb\", \"#rrggbbaa\", a palette letter or index, \"transparent\", or one of: {}",
                        names.join(", ")
                    );
                }
            }
            _ => bail!("{v} is not a color: write \"#rrggbb\", a palette letter or index, or a name"),
        };
        if self.state().palette_lock && !self.state().palette.is_empty() {
            let snapped = self.state().palette.snap(c);
            if snapped != c {
                let note =
                    format!("the palette is locked, so {} became its nearest color, {}", c.to_hex(), snapped.to_hex());
                if !self.notes.contains(&note) {
                    self.notes.push(note);
                }
                return Ok(snapped);
            }
        }
        Ok(c)
    }

    /// The palette as a line a color: its letter, index, value, and how many of the picture's pixels wear it.
    pub fn palette_lines(&self) -> String {
        let d = self.state();
        if d.palette.is_empty() {
            return "Palette: none (set_palette gives the document one; any \"#rrggbb\" can be drawn without)".into();
        }
        let mut used: HashMap<[u8; 3], usize> = HashMap::new();
        for px in qsketch_core::composite::flatten(d).to_rgba().chunks_exact(4).filter(|p| p[3] > 0) {
            *used.entry([px[0], px[1], px[2]]).or_default() += 1;
        }
        let name = if d.palette.name.is_empty() { String::new() } else { format!(" {:?}", d.palette.name) };
        let lock = if d.palette_lock { ", locked: every edit is snapped to it" } else { "" };
        let mut out = format!("Palette{name}, {}{lock}:", count(d.palette.len(), "color"));
        for (i, c) in d.palette.colors.iter().enumerate() {
            let n = used.get(&[c.r, c.g, c.b]).copied().unwrap_or(0);
            let mark = letter(i).map_or(String::new(), |l| format!("{l} = "));
            let wear = if n > 0 { format!(", {} here", count(n, "pixel")) } else { String::new() };
            out += &format!("\n  {mark}{} (index {i}{wear})", c.to_hex());
        }
        out
    }

    // ---- layers

    pub fn layer_names(&self) -> String {
        let named = |l: &qsketch_core::Layer| format!("{:?} (id {})", l.props.name, l.props.id);
        self.state().layers.iter().rev().map(named).collect::<Vec<_>>().join(", ")
    }

    /// The layers `value` names: a name (a `*` in it stands for anything), an id, or a list of either. Bottom to top.
    pub fn layers(&self, value: &Value) -> Result<Vec<usize>> {
        let d = self.state();
        let one = |v: &Value| -> Result<Vec<usize>> {
            let found: Vec<usize> = match v {
                Value::Number(n) => d.index_of(n.as_u64().unwrap_or(0)).into_iter().collect(),
                Value::String(s) => {
                    let named =
                        |f: &dyn Fn(&str) -> bool| (0..d.layers.len()).filter(|&i| f(d.layers[i].name())).collect();
                    let exact: Vec<usize> = named(&|n| n == s);
                    if exact.is_empty() && s.contains('*') {
                        named(&|n| matches(s, n))
                    } else {
                        exact
                    }
                }
                other => bail!("a layer is named by a string, or its id, not {other}"),
            };
            if found.is_empty() {
                bail!("no layer is called {v}; the layers, top first, are: {}", self.layer_names());
            }
            Ok(found)
        };
        let mut out = match value {
            Value::Array(list) => list.iter().map(one).collect::<Result<Vec<_>>>()?.concat(),
            v => one(v)?,
        };
        if out.is_empty() {
            bail!("name at least one layer; the layers, top first, are: {}", self.layer_names());
        }
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    /// The one layer argument `key` names; the active one when it is not given.
    pub fn layer(&self, a: &Args, key: &str) -> Result<usize> {
        let Some(v) = a.get(key) else { return Ok(self.state().active) };
        match self.layers(v)?.as_slice() {
            [i] => Ok(*i),
            many => bail!("{v} names {} layers: say which by its id ({})", many.len(), self.layer_names()),
        }
    }

    /// Refuses a layer whose pixels cannot be edited, and says what would let them be.
    pub fn paintable(&mut self, i: usize) -> Result<()> {
        let d = self.state();
        let l = &d.layers[i];
        let name = l.name().to_string();
        let drawn_from = match l.props.kind {
            LayerKind::Raster | LayerKind::Tilemap => None,
            LayerKind::Group => bail!("{name:?} is a group, which has no pixels of its own: name a layer in it"),
            LayerKind::Adjustment => bail!("{name:?} is an adjustment layer, which has no pixels: name another layer"),
            LayerKind::Shape => Some("shape"),
            LayerKind::Text => Some("text"),
            LayerKind::Smart => Some("smart object"),
        };
        if let Some(what) = drawn_from {
            bail!("{name:?} is drawn from its {what}: arrange_layers with action \"rasterize\" makes it pixels first");
        }
        if l.locked() {
            bail!("{name:?} is locked: set_layer with \"locked\": false unlocks it");
        }
        if let Some(g) = d.ancestors(i).iter().filter_map(|g| d.layer_by_id(*g)).find(|g| g.locked()) {
            bail!("{name:?} is in the locked group {:?}: set_layer with \"locked\": false unlocks it", g.name());
        }
        if !d.effectively_visible(i) {
            self.notes.push(format!("{name:?} is hidden, so render does not show this"));
        }
        Ok(())
    }

    /// `want`, or `want 2`, `want 3`... when a layer has that name already (a note says so).
    pub fn fresh_name(&mut self, want: &str) -> String {
        let taken = |n: &str| self.state().layers.iter().any(|l| l.name() == n);
        if !taken(want) {
            return want.to_string();
        }
        let name = (2..).map(|k| format!("{want} {k}")).find(|n| !taken(n)).unwrap_or_default();
        self.notes.push(format!("a layer is called {want:?} already: this one is {name:?}"));
        name
    }

    /// Runs `f` on the picture of each of `layers` in each of `frames`, once for a picture that frames share; the frame
    /// being shown stays. Answers how many pictures.
    pub fn each_cel(
        &mut self,
        layers: &[usize],
        frames: &[usize],
        mut f: impl FnMut(&mut DocState, usize) -> Result<()>,
    ) -> Result<usize> {
        let d = self.doc.state_mut();
        let keep = d.frame;
        let mut done = HashSet::new();
        for &frame in frames {
            d.set_frame(frame);
            for &i in layers {
                let owner = if d.layers[i].animated() { d.layers[i].cel_owner(frame) } else { 0 };
                if done.insert((i, owner)) {
                    f(d, i)?;
                }
            }
        }
        d.set_frame(keep);
        Ok(done.len())
    }

    /// What layer `i` holds, in a line: its name, how many pixels, and where they are.
    pub fn describe(&self, i: usize) -> String {
        let l = &self.state().layers[i];
        let held = match l.raster.bounds() {
            Some(b) => format!(
                "{}, x {} to {}, y {} to {}",
                count(opaque(&l.raster), "pixel"),
                b.x,
                b.right() - 1,
                b.y,
                b.bottom() - 1
            ),
            None => "empty".into(),
        };
        let shown = if self.state().is_animated() && l.animated() {
            format!(" in frame {}", self.state().frame + 1)
        } else {
            String::new()
        };
        format!("{:?}{shown}: {held}", l.name())
    }
}

/// How many pixels are not fully transparent.
fn opaque(r: &Raster) -> usize {
    let (w, h) = (r.width() as usize, r.height() as usize);
    let mut n = 0;
    for ty in 0..r.tiles_y() {
        for tx in 0..r.tiles_x() {
            let Some(t) = r.tile(tx, ty) else { continue };
            let (across, down) = (TILE.min(w - tx as usize * TILE), TILE.min(h - ty as usize * TILE));
            n += (0..down).map(|y| (0..across).filter(|&x| t.get(x, y).a > 0).count()).sum::<usize>();
        }
    }
    n
}

/// How many letters must change, come or go to make `a` of `b`.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut last = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let now = row[j];
            row[j] = (last + usize::from(a[i - 1] != b[j - 1])).min(row[j] + 1).min(row[j - 1] + 1);
            last = now;
        }
    }
    row[b.len()]
}

/// ` (did you mean "color"?); it takes: ...` for a word that is not one of `known`.
pub fn meant(stray: &str, known: &[&str]) -> String {
    let low = stray.to_lowercase();
    let near = known
        .iter()
        .find(|k| distance(&low, k) <= 2 || (low.len() > 3 && (k.starts_with(&low) || low.starts_with(*k))));
    let near = near.map_or(String::new(), |k| format!(" (did you mean {k:?}?)"));
    format!("{near}; it takes: {}", if known.is_empty() { "none".to_string() } else { known.join(", ") })
}

/// A tool's arguments, read leniently (a number may come as a string, two numbers as a list or as "1,2") and refused
/// plainly.
pub struct Args<'a> {
    pub map: &'a Map<String, Value>,
    pub tool: &'a str,
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|f: &f64| f.is_finite())
}

pub fn numbers(v: &Value) -> Option<Vec<f64>> {
    match v {
        Value::Array(a) => a.iter().map(number).collect(),
        Value::String(s) => s.split(',').map(|t| t.trim().parse::<f64>().ok().filter(|f| f.is_finite())).collect(),
        _ => None,
    }
}

/// The furthest a coordinate may lie from the canvas's corner: past it a line would take forever to walk.
pub const FAR: f64 = 100_000.0;

/// `v` as `N` whole numbers.
pub fn wholes<const N: usize>(v: &Value) -> Option<[i32; N]> {
    let list = numbers(v)?;
    let sound = list.len() == N && list.iter().all(|n| n.fract() == 0.0 && n.abs() <= FAR);
    sound.then(|| std::array::from_fn(|k| list[k] as i32))
}

impl<'a> Args<'a> {
    pub fn get(&self, key: &str) -> Option<&'a Value> {
        self.map.get(key).filter(|v| !v.is_null())
    }

    pub fn need(&self, key: &str) -> Result<&'a Value> {
        self.get(key).ok_or_else(|| anyhow!("{} needs {key:?}", self.tool))
    }

    pub fn str(&self, key: &str) -> Result<Option<&'a str>> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_str())),
            Some(other) => bail!("{key:?} is a string, not {other}"),
        }
    }

    pub fn num(&self, key: &str) -> Result<Option<f64>> {
        match self.get(key) {
            None => Ok(None),
            Some(v) => number(v).map(Some).ok_or_else(|| anyhow!("{key:?} is a number, not {v}")),
        }
    }

    /// A whole number from `lo` to `hi`.
    pub fn whole(&self, key: &str, lo: u32, hi: u32) -> Result<Option<u32>> {
        match self.num(key)? {
            None => Ok(None),
            Some(n) if n.fract() == 0.0 && n >= lo as f64 && n <= hi as f64 => Ok(Some(n as u32)),
            Some(n) => bail!("{key:?} is a whole number from {lo} to {hi}, not {n}"),
        }
    }

    pub fn flag(&self, key: &str) -> Result<Option<bool>> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(Value::String(s)) if s == "true" || s == "false" => Ok(Some(s == "true")),
            Some(other) => bail!("{key:?} is true or false, not {other}"),
        }
    }

    pub fn on(&self, key: &str) -> Result<bool> {
        Ok(self.flag(key)?.unwrap_or(false))
    }

    /// `N` whole numbers, `as_said` being how they are written.
    pub fn wholes<const N: usize>(&self, key: &str, as_said: &str) -> Result<Option<[i32; N]>> {
        match self.get(key) {
            None => Ok(None),
            Some(v) => wholes(v)
                .map(Some)
                .ok_or_else(|| anyhow!("{key:?} is {as_said}, whole numbers (at most {FAR} either way), not {v}")),
        }
    }

    pub fn point(&self, key: &str) -> Result<Option<[i32; 2]>> {
        self.wholes(key, "[x, y]")
    }

    /// A color argument.
    pub fn color(&self, s: &mut Session, key: &str) -> Result<Option<Rgba8>> {
        self.get(key).map(|v| s.color(v)).transpose()
    }

    /// The word argument `key` holds, which must be one of `words`; the first when it is not given.
    pub fn word(&self, key: &str, words: &[&'static str]) -> Result<&'static str> {
        let Some(said) = self.str(key)? else { return Ok(words[0]) };
        let low = said.to_lowercase();
        words
            .iter()
            .find(|w| **w == low)
            .copied()
            .ok_or_else(|| anyhow!("{key:?} is one of {}, not {said:?}", words.join(", ")))
    }
}
