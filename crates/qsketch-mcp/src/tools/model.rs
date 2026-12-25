//! The 3D model a texture belongs to. `model` attaches a `.glb` to the session, so that the other tools can show
//! where its faces lie on the canvas and how the paint looks on it. The model is not part of the document: attaching
//! it takes no undo step, undo does not let it go, and it stays when another document is made or opened.
//!
//! UVs go by shares of the canvas, whatever size it is, and the texture repeats past its edges (glTF's default).

use std::collections::HashSet;
use std::ops::Range;

use qsketch_3d::mesh::{embedded_texture, palette_regions, Mesh};

use super::*;

/// What the session holds beside its document.
#[derive(Default)]
pub(crate) struct Attached {
    model: Option<Model>,
    /// A document was made or opened: until then the session's blank one may give way to a model's texture.
    opened: bool,
}

struct Model {
    path: PathBuf,
    mesh: Mesh,
    parts: Vec<ModelPart>,
    /// The texture inside the file, and its format.
    texture: Option<(Raster, &'static str)>,
    /// What else the answer has to say about the file.
    remarks: Vec<String>,
}

struct ModelPart {
    name: String,
    triangles: Range<u32>,
    /// Whether the file shows it: a variant in a slot, or a hidden node, does not.
    shown: bool,
}

// ---- reading a file from outside

/// The largest file read.
const FILE_MOST: u64 = 256 << 20;
const TRIANGLES_MOST: u64 = 1_000_000;
const VERTICES_MOST: u64 = 2_000_000;
const NODES_MOST: usize = 100_000;
const PRIMITIVES_MOST: usize = 100_000;
const KEYS_MOST: u64 = 5_000_000;

fn list_of<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// The JSON of a `.glb`.
fn json_of(bytes: &[u8]) -> Result<Value> {
    if bytes.get(..4) != Some(b"glTF") {
        bail!("not a binary glTF (.glb) file");
    }
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let length = word(12).filter(|_| word(16) == Some(0x4E4F_534A)).ok_or_else(|| anyhow!("it has no JSON chunk"))?;
    let chunk = 20usize.checked_add(length as usize).and_then(|end| bytes.get(20..end));
    serde_json::from_slice(chunk.ok_or_else(|| anyhow!("the file is cut short"))?).context("its JSON is invalid")
}

/// Refuses a file that would take the reader forever or all the memory: nodes used over and over (a cycle among
/// them), numbers that point past the file, and more triangles than painting a model could want.
fn sound(root: &Value, length: u64) -> Result<()> {
    for list in ["accessors", "bufferViews"] {
        for v in list_of(root, list) {
            for key in ["byteOffset", "byteLength", "byteStride", "count"] {
                if v.get(key).and_then(Value::as_u64).is_some_and(|n| n > length) {
                    bail!("an entry of its {list} points past the end of the file ({key})");
                }
            }
        }
    }
    let (nodes, meshes) = (list_of(root, "nodes"), list_of(root, "meshes"));
    if nodes.len() > NODES_MOST {
        bail!("it has {} nodes, and {NODES_MOST} is the most read", nodes.len());
    }
    let count_of = |i: Option<&Value>| {
        let i = i.and_then(Value::as_u64)? as usize;
        list_of(root, "accessors").get(i)?.get("count")?.as_u64()
    };
    // (the roots as the reader finds them)
    let scene = root.get("scene").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mut todo: Vec<u64> = match list_of(root, "scenes").get(scene).and_then(|s| s.get("nodes")) {
        Some(n) => n.as_array().into_iter().flatten().filter_map(Value::as_u64).collect(),
        None => {
            let child: HashSet<u64> =
                nodes.iter().flat_map(|n| list_of(n, "children")).filter_map(Value::as_u64).collect();
            (0..nodes.len() as u64).filter(|i| !child.contains(i)).collect()
        }
    };
    let mut seen = HashSet::new();
    let (mut triangles, mut vertices, mut primitives) = (0u64, 0u64, 0usize);
    while let Some(i) = todo.pop() {
        let Some(node) = nodes.get(i as usize) else { continue };
        if !seen.insert(i) {
            bail!("its node {i} is used more than once, which glTF does not allow");
        }
        todo.extend(list_of(node, "children").iter().filter_map(Value::as_u64));
        let Some(mesh) = node.get("mesh").and_then(Value::as_u64).and_then(|m| meshes.get(m as usize)) else {
            continue;
        };
        for p in list_of(mesh, "primitives") {
            primitives += 1;
            let points = count_of(p.pointer("/attributes/POSITION")).unwrap_or(0);
            vertices += points;
            triangles += count_of(p.get("indices")).unwrap_or(points) / 3;
            if primitives > PRIMITIVES_MOST || vertices > VERTICES_MOST || triangles > TRIANGLES_MOST {
                bail!("it is too large: {TRIANGLES_MOST} triangles and {VERTICES_MOST} vertices are the most read");
            }
        }
    }
    let mut keys = 0u64;
    for a in list_of(root, "animations") {
        let samplers = list_of(a, "samplers");
        for c in list_of(a, "channels") {
            let s = c.get("sampler").and_then(Value::as_u64).and_then(|s| samplers.get(s as usize));
            keys += s.map_or(0, |s| count_of(s.get("input")).unwrap_or(0) + count_of(s.get("output")).unwrap_or(0));
            if keys > KEYS_MOST {
                bail!("its animations have more than {KEYS_MOST} keys");
            }
        }
    }
    Ok(())
}

fn load(path: &Path) -> Result<Model> {
    let about = std::fs::metadata(path).ok().filter(|m| m.is_file());
    let Some(about) = about else { bail!("there is no file {}", path.display()) };
    if about.len() > FILE_MOST {
        bail!("{} is {} MB, and {} is the most read", path.display(), about.len() >> 20, FILE_MOST >> 20);
    }
    let reading = || format!("reading {} (model takes a .glb)", path.display());
    let bytes = std::fs::read(path).with_context(reading)?;
    let root = json_of(&bytes).with_context(reading)?;
    sound(&root, bytes.len() as u64).with_context(reading)?;
    let mut mesh = Mesh::from_glb(&bytes).with_context(reading)?;
    let wild = |v: &[f32], most: f32| v.iter().any(|c| c.is_nan() || c.abs() > most);
    if mesh.vertices.iter().any(|v| wild(&v.position, 1e12) || wild(&v.uv, 1e6)) {
        bail!("{} has a vertex or a UV that is not a number, or is absurdly far out", path.display());
    }
    mesh.animations.clear();

    let shown = qsketch_3d::shown_by_name(&mesh.parts, |_| None);
    let mut parts: Vec<ModelPart> = mesh
        .parts
        .iter()
        .zip(shown)
        .map(|(p, shown)| ModelPart { name: p.name.clone(), triangles: p.triangles.clone(), shown })
        .collect();
    if parts.is_empty() {
        // (the reader names parts only when there are two or more)
        let node = mesh.pieces.first().and_then(|p| list_of(&root, "nodes").get(p.node));
        let of_mesh = node.and_then(|n| n.get("mesh")?.as_u64());
        let name = [node, of_mesh.and_then(|m| list_of(&root, "meshes").get(m as usize))]
            .into_iter()
            .flatten()
            .find_map(|v| v.get("name")?.as_str().filter(|s| !s.is_empty()))
            .unwrap_or("model");
        parts.push(ModelPart { name: name.to_string(), triangles: 0..mesh.triangle_count() as u32, shown: true });
    }

    let mut remarks = Vec::new();
    let texture = match embedded_texture(&bytes) {
        Some(image) => match image_io::decode_bytes(&image.bytes) {
            Ok(r) => Some((r, image.extension)),
            Err(e) => {
                remarks.push(format!("Its texture could not be read: {e}."));
                None
            }
        },
        None => None,
    };
    let colored: HashSet<u64> = list_of(&root, "materials")
        .iter()
        .filter_map(|m| m.pointer("/pbrMetallicRoughness/baseColorTexture/index")?.as_u64())
        .collect();
    if colored.len() > 1 {
        remarks.push(format!(
            "It has {} textures; this server takes the faces of all of them to lie on the one canvas.",
            colored.len()
        ));
    }
    if list_of(&root, "extensionsUsed").iter().any(|e| e.as_str() == Some("KHR_texture_transform")) {
        remarks.push("It moves its UVs with KHR_texture_transform, which is not applied here.".into());
    }
    if palette_regions(&bytes).is_some() {
        remarks.push(
            "Its texture has regions with their own palettes, which the app's window holds paint to; \
             this server does not."
                .into(),
        );
    }
    Ok(Model { path: path.to_path_buf(), mesh, parts, texture, remarks })
}

// ---- where the faces lie

/// How far into a pixel a face must reach to count, so that a face ending on a pixel's edge does not take the next.
const SLIVER: f64 = 1e-3;
/// The most times over that the texture's repeats are followed, either way, for one face.
const REPEATS_MOST: i64 = 16;

/// Which repeats of the texture lie under `values` (one coordinate of a face's UVs).
fn repeats(values: [f64; 3]) -> (i64, i64) {
    let low = values.into_iter().fold(f64::INFINITY, f64::min);
    let high = values.into_iter().fold(f64::NEG_INFINITY, f64::max);
    let first = (low + 1e-6).floor() as i64;
    (first, ((high - 1e-6).ceil() as i64 - 1).max(first))
}

impl Model {
    fn corners(&self, triangle: usize) -> [[f64; 2]; 3] {
        [0, 1, 2].map(|k| {
            let v = &self.mesh.vertices[self.mesh.indices[triangle * 3 + k] as usize];
            [f64::from(v.uv[0]), f64::from(v.uv[1])]
        })
    }

    /// The pixels of a `w` by `h` canvas that the faces flagged in `which` lie over, however little of one.
    fn covered(&self, which: &[bool], w: u32, h: u32) -> Result<Vec<bool>> {
        let (wide, tall) = (w as usize, h as usize);
        let mut out = vec![false; wide * tall];
        let mut work = 0u64;
        for t in (0..self.mesh.triangle_count()).filter(|&t| which[t]) {
            let uv = self.corners(t);
            let (u0, u1) = repeats(uv.map(|p| p[0]));
            let (v0, v1) = repeats(uv.map(|p| p[1]));
            if u1 - u0 >= REPEATS_MOST || v1 - v0 >= REPEATS_MOST {
                out.fill(true);
                continue;
            }
            for (i, j) in (u0..=u1).flat_map(|i| (v0..=v1).map(move |j| (i, j))) {
                let p = uv.map(|p| [(p[0] - i as f64) * w as f64, (p[1] - j as f64) * h as f64]);
                rows_of(p, w, h, |y, x0, x1| {
                    work += (x1 - x0 + 1) as u64;
                    out[y * wide + x0..=y * wide + x1].fill(true);
                });
            }
            if work > 1 << 31 {
                bail!("its faces lie over one another too many times to work out on a canvas of {w} x {h}");
            }
        }
        Ok(out)
    }

    /// The box of the canvas that a part's faces lie in.
    fn lies_in(&self, part: &ModelPart, w: u32, h: u32) -> String {
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in part.triangles.clone().flat_map(|t| self.corners(t as usize)) {
            for a in 0..2 {
                low[a] = low[a].min(p[a]);
                high[a] = high[a].max(p[a]);
            }
        }
        if low[0] > high[0] {
            return "no faces".into();
        }
        if low.iter().any(|&v| v < -1e-4) || high.iter().any(|&v| v > 1.0001) {
            return "UVs past the canvas's edges, where the texture repeats".into();
        }
        let span = |a: usize, side: u32| {
            let first = ((low[a] * side as f64 + SLIVER).floor().max(0.0) as u32).min(side - 1);
            let last = (high[a] * side as f64 - SLIVER).ceil() as i64 - 1;
            (first, last.clamp(i64::from(first), i64::from(side - 1)))
        };
        let ((x0, x1), (y0, y1)) = (span(0, w), span(1, h));
        format!("x {x0} to {x1}, y {y0} to {y1}")
    }

    /// What the file holds, and where it lies on a `w` by `h` canvas.
    fn said(&self, w: u32, h: u32) -> Result<String> {
        let n = self.mesh.triangle_count();
        let covered = self.covered(&vec![true; n], w, h)?.iter().filter(|&&c| c).count();
        let share = 100.0 * covered as f64 / (w as f64 * h as f64);
        let mut out = format!(
            "{}: {}, {} in all. Its faces cover {share:.0}% of the {w} x {h} canvas.",
            self.path.display(),
            count(self.parts.len(), "part"),
            count(n, "triangle")
        );
        out += "\nParts, with their triangles and the box of the canvas each lies in:";
        const LISTED: usize = 100;
        for p in self.parts.iter().take(LISTED) {
            let hidden = if p.shown { "" } else { " (not shown by the file)" };
            let tris = p.triangles.len();
            out += &format!("\n  {:?}: {tris}, {}{hidden}", p.name, self.lies_in(p, w, h));
        }
        if self.parts.len() > LISTED {
            out += &format!("\n  and {} more", self.parts.len() - LISTED);
        }
        match &self.texture {
            Some((r, format)) => {
                let (tw, th) = (r.width(), r.height());
                out += &format!("\nIts texture: a {tw} x {th} {format} inside the file.");
                if (tw, th) != (w, h) {
                    out += " The canvas is another size: UVs go by shares of the canvas, so the faces lie on it \
                            all the same.";
                }
            }
            None => out += "\nIt has no texture inside it.",
        }
        for r in &self.remarks {
            out += &format!("\n{r}");
        }
        Ok(out)
    }
}

/// Calls `row(y, first x, last x)` for each row of a `w` by `h` canvas that the triangle `p`, in pixels, lies over. A
/// triangle with no area (a face that takes its color from one spot or line) lies over the pixels it touches.
fn rows_of(p: [[f64; 2]; 3], w: u32, h: u32, mut row: impl FnMut(usize, usize, usize)) {
    let span = |values: [f64; 3], side: u32| {
        let low = values.into_iter().fold(f64::INFINITY, f64::min);
        let high = values.into_iter().fold(f64::NEG_INFINITY, f64::max);
        let first = (low + SLIVER).floor();
        let last = ((high - SLIVER).ceil() - 1.0).max(first);
        (first.max(0.0) as i64, last.min(side as f64 - 1.0) as i64)
    };
    let (y0, y1) = span(p.map(|p| p[1]), h);
    for y in y0..=y1 {
        let (top, bottom) = (y as f64 - SLIVER, y as f64 + 1.0 + SLIVER);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
            // (the part of this edge that is in the row)
            let (mut from, mut to) = (0.0f64, 1.0f64);
            let rise = b[1] - a[1];
            if rise == 0.0 {
                if a[1] < top || a[1] > bottom {
                    continue;
                }
            } else {
                let (s, e) = ((top - a[1]) / rise, (bottom - a[1]) / rise);
                (from, to) = (from.max(s.min(e)), to.min(s.max(e)));
                if from > to {
                    continue;
                }
            }
            for k in [from, to] {
                let x = a[0] + (b[0] - a[0]) * k;
                (low, high) = (low.min(x), high.max(x));
            }
        }
        if low <= high {
            let first = (low + SLIVER).floor();
            let last = ((high - SLIVER).ceil() - 1.0).max(first).min(w as f64 - 1.0);
            let first = first.max(0.0);
            if first <= last {
                row(y as usize, first as usize, last as usize);
            }
        }
    }
}

// ---- the tool

pub(super) fn schema_of() -> Value {
    schema(
        json!({
            "path": text("The .glb to attach, in place of one attached before. Without it, the answer is about the one attached."),
            "open_texture": yes("Open the model's own texture as the document. Default: only while no document has been made or opened."),
            "discard": yes("open_texture: give up unsaved changes to the open document."),
            "detach": yes("Let the model go."),
        }),
        &[],
    )
}

pub(super) fn run(s: &mut Session, a: &Args) -> Result<Reply> {
    let path = file_path(a, "path")?;
    let open = a.flag("open_texture")?;
    if a.on("detach")? {
        if path.is_some() || open == Some(true) {
            bail!("\"detach\" lets the model go: leave out \"path\" and \"open_texture\", or leave out \"detach\"");
        }
        let Some(was) = s.attached.model.take() else { bail!("no model is attached") };
        return Ok(Reply::text(format!("Let go of {}. The document is as it was.", was.path.display())));
    }
    let new = path.as_deref().map(load).transpose()?;
    let Some(model) = new.as_ref().or(s.attached.model.as_ref()) else {
        bail!("no model is attached: \"path\" names a .glb");
    };
    let open =
        open.unwrap_or_else(|| new.is_some() && model.texture.is_some() && !s.attached.opened && !s.doc.is_modified());
    let texture = if open {
        let Some((r, _)) = &model.texture else {
            bail!("{} has no texture inside it to open: new_document makes a canvas for it", model.path.display());
        };
        unsaved(s, a)?;
        sized(r.width() as i32, r.height() as i32)?;
        let mut state = DocState::new(r.width(), r.height(), None);
        state.layers[0].raster = r.clone();
        state.layers[0].props.name = "Texture".into();
        Some(Document::from_state(state, stem(&model.path), None, "Open"))
    } else {
        None
    };
    let (w, h) = match &texture {
        Some(d) => (d.state().width, d.state().height),
        None => (s.state().width, s.state().height),
    };
    let mut said = model.said(w, h)?;
    said = format!("{} {said}", if new.is_some() { "Attached" } else { "The model attached is" });
    // (nothing above has changed anything; from here on nothing fails)
    if let Some(doc) = texture {
        s.doc = doc;
        s.checkpoints.clear();
        s.attached.opened = true;
        said += &format!("\nThe document is now that texture, {w} x {h}, on one layer, \"Texture\".");
    }
    if new.is_some() {
        s.attached.model = new;
    }
    Ok(Reply::text(said))
}

/// A document was made or opened: the model stays, and the answer says so.
pub(super) fn opened(s: &mut Session) {
    s.attached.opened = true;
    let (w, h) = (s.state().width, s.state().height);
    let Some(m) = &s.attached.model else { return };
    let mut note = format!("the model {} stays attached (model with \"detach\": true lets it go)", m.path.display());
    if let Some((r, _)) = m.texture.as_ref().filter(|(r, _)| (r.width(), r.height()) != (w, h)) {
        let (tw, th) = (r.width(), r.height());
        note += &format!("; its texture is {tw} x {th}, and its UVs go by shares of this {w} x {h} canvas");
    }
    s.notes.push(note);
}
