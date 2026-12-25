//! The 3D model a texture belongs to. `model` attaches a `.glb` to the session, so that the other tools can show
//! where its faces lie on the canvas and how the paint looks on it. The model is not part of the document: attaching
//! it takes no undo step, undo does not let it go, and it stays when another document is made or opened.
//!
//! UVs go by shares of the canvas, whatever size it is, and the texture repeats past its edges (glTF's default).

use std::collections::HashSet;
use std::ops::Range;

use qsketch_3d::camera::{model_matrix, mul, Mat4, Orbit};
use qsketch_3d::mesh::{embedded_texture, palette_regions, texture_look, Mesh};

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
    /// Texels with less alpha than this are not drawn, when the material says so.
    cutoff: Option<f32>,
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
    let cutoff = texture_look(&bytes).alpha_cutoff;
    Ok(Model { path: path.to_path_buf(), mesh, parts, texture, remarks, cutoff })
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

// ---- which parts

impl Model {
    fn names(&self) -> String {
        list_said(self.parts.iter().take(100).map(|p| format!("{:?}", p.name)))
    }

    /// The parts `value` names: a name (a `*` in it stands for anything), or a list of names.
    fn pick(&self, value: &Value) -> Result<Vec<usize>> {
        let asked = match value {
            Value::Array(list) if !list.is_empty() => list.iter().collect(),
            v => vec![v],
        };
        let mut out = Vec::new();
        for v in asked {
            let Some(want) = v.as_str() else {
                bail!("a part is named by a string, not {v}; the parts are: {}", self.names())
            };
            let named = |f: &dyn Fn(&str) -> bool| -> Vec<usize> {
                (0..self.parts.len()).filter(|&i| f(&self.parts[i].name)).collect()
            };
            let mut found = named(&|n| n == want);
            if found.is_empty() && want.contains('*') {
                found = named(&|n| crate::session::matches(want, n));
            }
            if found.is_empty() {
                bail!("no part is called {want:?}; the parts are: {}", self.names());
            }
            out.extend(found);
        }
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    /// A flag a triangle: whether it is in one of `parts`.
    fn triangles_of(&self, parts: impl IntoIterator<Item = usize>) -> Vec<bool> {
        let mut out = vec![false; self.mesh.triangle_count()];
        for i in parts {
            let r = &self.parts[i].triangles;
            out[r.start as usize..r.end as usize].fill(true);
        }
        out
    }

    fn shown_triangles(&self) -> Vec<bool> {
        self.triangles_of((0..self.parts.len()).filter(|&i| self.parts[i].shown))
    }
}

fn attached(s: &Session) -> Result<&Model> {
    s.attached.model.as_ref().ok_or_else(|| anyhow!("no model is attached: model with \"path\" attaches a .glb"))
}

// ---- the faces' edges over a render

const LINE: Rgba8 = Rgba8::new(0xf2, 0xf4, 0xf8, 0xf0);
const UNDER: Rgba8 = Rgba8::new(0x08, 0x08, 0x0c, 0xb0);
/// The most edges drawn: more would cover the picture they lie on.
const EDGES_MOST: usize = 60_000;

/// The part of the line from `a` to `b` that lies in the box from (0, 0) to `far`.
fn clipped(a: [f64; 2], b: [f64; 2], far: [f64; 2]) -> Option<[[f64; 2]; 2]> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for k in 0..2 {
        let step = b[k] - a[k];
        if step == 0.0 {
            if a[k] < 0.0 || a[k] > far[k] {
                return None;
            }
        } else {
            let (s, e) = (-a[k] / step, (far[k] - a[k]) / step);
            (from, to) = (from.max(s.min(e)), to.min(s.max(e)));
        }
    }
    let at = |t: f64| [0, 1].map(|k| (a[k] + (b[k] - a[k]) * t).clamp(0.0, far[k]));
    (from <= to).then(|| [at(from), at(to)])
}

/// The pixels of the line from `a` to `b`.
fn walk(a: (i32, i32), b: (i32, i32), mut at: impl FnMut(i32, i32)) {
    let (dx, dy) = ((b.0 - a.0).abs(), -(b.1 - a.1).abs());
    let (sx, sy) = (if a.0 < b.0 { 1 } else { -1 }, if a.1 < b.1 { 1 } else { -1 });
    let ((mut x, mut y), mut off) = (a, dx + dy);
    loop {
        at(x, y);
        if (x, y) == b {
            break;
        }
        let twice = 2 * off;
        if twice >= dy {
            off += dy;
            x += sx;
        }
        if twice <= dx {
            off += dx;
            y += sy;
        }
    }
}

/// The edges of the faces that `uv` asks for, to lay over a picture of `region` of the canvas drawn at `zoom`: a see-
/// through picture of the same size, and what to say about it.
pub(super) fn uv_lines(
    s: &Session,
    a: &Args,
    region: IRect,
    canvas: (u32, u32),
    zoom: Zoom,
) -> Result<Option<(Raster, String)>> {
    let asked = match a.get("uv") {
        None | Some(Value::Bool(false)) => return Ok(None),
        Some(v) => v,
    };
    let m = attached(s)?;
    let which = match asked {
        Value::Bool(_) => m.shown_triangles(),
        names => m.triangles_of(m.pick(names)?),
    };
    let scale = match zoom {
        Zoom::Up(z) => f64::from(z),
        Zoom::Down(z) => 1.0 / f64::from(z),
    };
    let size = [f64::from(canvas.0), f64::from(canvas.1)];
    let (w, h) = (zoom.size(region.w as u32) as i32, zoom.size(region.h as u32) as i32);

    let mut lines = HashSet::new();
    let mut wrapped = false;
    for t in (0..m.mesh.triangle_count()).filter(|&t| which[t]) {
        let uv = m.corners(t);
        let (u0, u1) = repeats(uv.map(|p| p[0]));
        let (v0, v1) = repeats(uv.map(|p| p[1]));
        wrapped |= (u0, u1, v0, v1) != (0, 0, 0, 0);
        if u1 - u0 >= REPEATS_MOST || v1 - v0 >= REPEATS_MOST {
            continue;
        }
        for (i, j) in (u0..=u1).flat_map(|i| (v0..=v1).map(move |j| (i, j))) {
            let p = uv.map(|p| [(p[0] - i as f64) * size[0], (p[1] - j as f64) * size[1]]);
            for (from, to) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                let Some(on_canvas) = clipped(from, to, size) else { continue };
                // (a line on the canvas's far edge is drawn in its last row of pixels)
                let [from, to] = on_canvas.map(|p| {
                    let [x, y] = [0, 1].map(|k| (p[k] * scale + SLIVER).min(size[k] * scale - 1.0).max(0.0));
                    [x - f64::from(region.x) * scale, y - f64::from(region.y) * scale]
                });
                // (and so is one on the far edge of the region)
                let Some(seen) = clipped(from, to, [f64::from(w) + 0.5, f64::from(h) + 0.5]) else { continue };
                let [from, to] = seen.map(|p| ((p[0] as i32).min(w - 1), (p[1] as i32).min(h - 1)));
                lines.insert((from.min(to), from.max(to)));
            }
        }
        if lines.len() > EDGES_MOST {
            bail!("there are more edges than can be told apart: \"uv\" takes part names, to draw some of them");
        }
    }

    let mut over = Raster::new(w as u32, h as u32);
    for &(from, to) in &lines {
        walk(from, to, |x, y| {
            for (x, y) in IRect::new(x - 1, y - 1, 3, 3).intersect(&IRect::new(0, 0, w, h)).iter() {
                over.set_pixel(x, y, UNDER);
            }
        });
    }
    for &(from, to) in &lines {
        walk(from, to, |x, y| over.set_pixel(x, y, LINE));
    }
    let mut said = if lines.is_empty() {
        ", and no face's edge is in it".to_string()
    } else {
        ", the edges of the model's faces drawn over it".to_string()
    };
    if wrapped {
        said += " (some UVs are past the canvas's edges: they are drawn where the repeating texture has them)";
    }
    Ok(Some((over, said)))
}

// ---- selecting a part

/// What `select` with `what: "part"` picks: the pixels the parts' faces lie over, and with `by`, some past their edges
/// where no other face lies.
pub(super) fn part_mask(s: &mut Session, a: &Args, by: f32) -> Result<Mask> {
    let m = attached(s)?;
    let Some(names) = a.get("part") else { bail!("part needs \"part\", a name or a list: {}", m.names()) };
    let which = m.triangles_of(m.pick(names)?);
    let others: Vec<bool> = which.iter().map(|&w| !w).collect();
    let (w, h) = (s.state().width, s.state().height);
    let (own, others) = (m.covered(&which, w, h)?, m.covered(&others, w, h)?);
    let mut mask = Mask::new(w, h);
    let pixels = || (0..h as i32).flat_map(|y| (0..w as i32).map(move |x| (x, y)));
    pixels().zip(&own).filter(|(_, &o)| o).for_each(|((x, y), _)| mask.set(x, y, 255));
    mask.recompute_bounds();
    if a.get("by").is_some() && !mask.is_empty() {
        let grown = hard(&mask.expanded(by), 128);
        for ((x, y), (&own, &other)) in pixels().zip(own.iter().zip(&others)) {
            if !own && !other && grown.get(x, y) > 0 {
                mask.set(x, y, 255);
            }
        }
        mask.recompute_bounds();
    }
    let shared = own.iter().zip(&others).filter(|(&a, &b)| a && b).count();
    if shared > 0 {
        s.notes.push(format!(
            "{} of the part's pixels lie under other parts' faces too, so paint there shows on both",
            shared
        ));
    }
    Ok(mask)
}

// ---- the model wearing the picture

/// What is behind the model when `background` says nothing.
const ROOM: Rgba8 = Rgba8::rgb(0x2c, 0x2e, 0x35);
/// The most pixels of triangles' boxes a preview goes over: a model can lie over itself only so often.
const PREVIEW_WORK: u64 = 400_000_000;

/// A triangle's corner as the camera has it.
#[derive(Clone, Copy)]
struct Corner {
    clip: [f32; 4],
    uv: [f32; 2],
    normal: [f32; 3],
}

fn between(a: Corner, b: Corner, t: f32) -> Corner {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Corner {
        clip: [0, 1, 2, 3].map(|k| mix(a.clip[k], b.clip[k])),
        uv: [0, 1].map(|k| mix(a.uv[k], b.uv[k])),
        normal: [0, 1, 2].map(|k| mix(a.normal[k], b.normal[k])),
    }
}

/// What of a triangle lies beyond the camera's near plane (up to four corners), so that a close look cuts a model
/// open rather than turning it inside out.
fn in_front(corners: [Corner; 3]) -> Vec<Corner> {
    let mut out = Vec::with_capacity(4);
    for k in 0..3 {
        let (a, b) = (corners[k], corners[(k + 1) % 3]);
        if a.clip[2] >= 0.0 {
            out.push(a);
        }
        if (a.clip[2] >= 0.0) != (b.clip[2] >= 0.0) {
            out.push(between(a, b, a.clip[2] / (a.clip[2] - b.clip[2])));
        }
    }
    out
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 {
        v.map(|c| c / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}

struct Canvas {
    side: usize,
    rgba: Vec<u8>,
    depth: Vec<f32>,
}

/// The texture as a preview reads it: the nearest texel, repeating.
struct Skin {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
    cutoff: f32,
}

impl Skin {
    fn at(&self, uv: [f32; 2]) -> Option<[u8; 4]> {
        let texel = |v: f32, n: usize| ((v.rem_euclid(1.0) * n as f32) as usize).min(n - 1);
        let k = (texel(uv[1], self.h) * self.w + texel(uv[0], self.w)) * 4;
        let c = &self.rgba[k..k + 4];
        (c[3] > 0 && f32::from(c[3]) / 255.0 >= self.cutoff).then(|| [c[0], c[1], c[2], c[3]])
    }
}

/// A texel's color lit as the app's Model panel lights it: a key light from above and to the front, and more light
/// from the sky than from the ground. A see-through part of it shows mid gray.
fn lit(c: [u8; 4], normal: [f32; 3]) -> [u8; 3] {
    let key_from = unit([0.45, 0.8, 0.55]);
    let key = (0..3).map(|k| normal[k] * key_from[k]).sum::<f32>().max(0.0);
    let light = 0.35 + 0.3 * (0.5 + 0.5 * normal[1]) + 0.65 * key;
    let alpha = f32::from(c[3]) / 255.0;
    let gain = light.powf(1.0 / 2.2);
    [0, 1, 2].map(|k| {
        let flat = f32::from(c[k]) / 255.0 * alpha + 0.5 * (1.0 - alpha);
        (flat * gain * 255.0).round().min(255.0) as u8
    })
}

impl Canvas {
    fn triangle(&mut self, corners: [Corner; 3], skin: &Skin, work: &mut u64) {
        let side = self.side as f32;
        // (where each corner falls, how deep, and one over its distance, by which the rest goes straight on the screen)
        let p = corners.map(|c| {
            let near = 1.0 / c.clip[3];
            [(c.clip[0] * near + 1.0) / 2.0 * side, (1.0 - c.clip[1] * near) / 2.0 * side, c.clip[2] * near, near]
        });
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        // (seen from behind, a thin surface is lit as if it faced the camera; y goes down here)
        let facing = if area < 0.0 { 1.0 } else { -1.0 };
        let span = |a: usize| {
            let low = p.iter().map(|p| p[a]).fold(f32::INFINITY, f32::min);
            let high = p.iter().map(|p| p[a]).fold(f32::NEG_INFINITY, f32::max);
            (low - 0.5).ceil().max(0.0) as usize..(high - 0.5).floor().min(side - 1.0) as i64 as usize + 1
        };
        let off = |a: usize| p.iter().all(|p| p[a] < 0.0) || p.iter().all(|p| p[a] > side);
        if off(0) || off(1) {
            return;
        }
        let (xs, ys) = (span(0), span(1));
        *work += (xs.len() * ys.len()) as u64;
        for y in ys {
            for x in xs.clone() {
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let share =
                    |a: [f32; 4], b: [f32; 4]| ((b[0] - a[0]) * (cy - a[1]) - (b[1] - a[1]) * (cx - a[0])) / area;
                let b = [share(p[1], p[2]), share(p[2], p[0]), share(p[0], p[1])];
                if b.iter().any(|&b| b < -1e-5) {
                    continue;
                }
                let sum = |f: &dyn Fn(usize) -> f32| b[0] * f(0) + b[1] * f(1) + b[2] * f(2);
                let at = y * self.side + x;
                let depth = sum(&|k| p[k][2]);
                if depth >= self.depth[at] {
                    continue;
                }
                let near = sum(&|k| p[k][3]);
                let spread = |f: &dyn Fn(usize) -> f32| sum(&|k| f(k) * p[k][3]) / near;
                let uv = [0, 1].map(|a| spread(&|k| corners[k].uv[a]));
                let Some(texel) = skin.at(uv) else { continue };
                let normal = unit([0, 1, 2].map(|a| spread(&|k| corners[k].normal[a]) * facing));
                let [r, g, bl] = lit(texel, normal);
                self.depth[at] = depth;
                self.rgba[at * 4..at * 4 + 4].copy_from_slice(&[r, g, bl, 255]);
            }
        }
    }
}

/// The faces flagged in `which` wearing `texture`, `side` pixels square, see-through where there is no model.
fn drawn(m: &Model, which: &[bool], skin: &Skin, side: usize, orbit: Orbit) -> Result<Raster> {
    let hidden: Vec<bool> = which.iter().map(|&w| !w).collect();
    let (center, radius) = m.mesh.bounds_without(&hidden);
    let matrix: Mat4 = mul(&orbit.view_proj(1.0), &model_matrix(center, radius, 0));
    let corners: Vec<Corner> = m
        .mesh
        .vertices
        .iter()
        .map(|v| {
            let p = v.position;
            let clip =
                [0, 1, 2, 3].map(|r| matrix[r] * p[0] + matrix[4 + r] * p[1] + matrix[8 + r] * p[2] + matrix[12 + r]);
            Corner { clip, uv: v.uv, normal: v.normal }
        })
        .collect();
    let mut canvas = Canvas { side, rgba: vec![0; side * side * 4], depth: vec![f32::INFINITY; side * side] };
    let mut work = 0;
    for (t, tri) in m.mesh.indices.chunks_exact(3).enumerate() {
        if !which[t] {
            continue;
        }
        let cut = in_front([0, 1, 2].map(|k| corners[tri[k] as usize]));
        for k in 1..cut.len().saturating_sub(1) {
            canvas.triangle([cut[0], cut[k], cut[k + 1]], skin, &mut work);
        }
        if work > PREVIEW_WORK {
            bail!(
                "the model lies over itself too many times to draw: \"part\" shows some of it, or a smaller \"size\""
            );
        }
    }
    Ok(Raster::from_rgba(side as u32, side as u32, &canvas.rgba))
}

/// What only the preview takes, and what it does not.
const PREVIEW_ONLY: [&str; 4] = ["yaw", "pitch", "magnify", "part"];
const CANVAS_ONLY: [&str; 7] = ["zoom", "region", "grid", "tiled", "onion", "selection", "uv"];

/// Whether `render` was asked for the model rather than the canvas, refusing what goes with the other.
pub(super) fn wants_preview(a: &Args) -> Result<bool> {
    let model = a.word("view", &["canvas", "model"])? == "model";
    let asked = |key: &&str| !matches!(a.get(key), None | Some(Value::Bool(false)));
    if model {
        if let Some(key) = CANVAS_ONLY.iter().find(|k| asked(k)) {
            let instead =
                if *key == "zoom" { " (\"magnify\" comes closer, \"size\" makes a larger picture)" } else { "" };
            bail!("{key:?} is for the canvas, not the model: leave it out{instead}");
        }
    } else if let Some(key) = PREVIEW_ONLY.iter().find(|k| asked(k)) {
        bail!("{key:?} goes with \"view\": \"model\"");
    }
    Ok(model)
}

/// The `render` of the model wearing frame `which` of `d`.
pub(super) fn preview(s: &mut Session, a: &Args, d: &DocState, which: &[usize]) -> Result<Reply> {
    let [frame] = which else { bail!("the model wears one frame at a time: name one \"frame\"") };
    let yaw = a.num("yaw")?.unwrap_or(35.0);
    let pitch = a.num("pitch")?.unwrap_or(25.0);
    let magnify = a.num("magnify")?.unwrap_or(1.0);
    if !(-90.0..=90.0).contains(&pitch) {
        bail!("\"pitch\" is from -90 (from below) to 90 (from above), not {pitch}");
    }
    if !(0.2..=20.0).contains(&magnify) {
        bail!("\"magnify\" is from 0.2 to 20, not {magnify}");
    }
    let side = a.whole("size", 64, PICTURE_MOST)?.unwrap_or(768);
    let backdrop = match a.str("background")? {
        None => Backdrop::Flat(ROOM),
        Some("checker") => Backdrop::Checker,
        Some(_) => match a.color(s, "background")? {
            Some(c) if c.a > 0 => Backdrop::Flat(c.with_alpha(255)),
            _ => Backdrop::Checker,
        },
    };
    let look = a.word("look", &["color", "silhouette", "gray"])?;
    let mut flat = qsketch_core::anim::render_frame(d, *frame);
    if look != "color" {
        art::plain(&mut flat, look == "silhouette");
    }

    let m = attached(s)?;
    let (faces, shown) = match a.get("part") {
        Some(names) => {
            let parts = m.pick(names)?;
            let said = list_said(parts.iter().take(20).map(|&i| format!("{:?}", m.parts[i].name)));
            (m.triangles_of(parts), format!(", only {said}"))
        }
        None => {
            let hidden = m.parts.iter().filter(|p| !p.shown).count();
            let said = if hidden > 0 {
                format!(", without the {} the file does not show (\"part\" shows any)", count(hidden, "part"))
            } else {
                String::new()
            };
            (m.shown_triangles(), said)
        }
    };
    let skin = Skin {
        w: flat.width() as usize,
        h: flat.height() as usize,
        rgba: flat.to_rgba(),
        cutoff: m.cutoff.unwrap_or(0.0),
    };
    let orbit = Orbit {
        yaw: (yaw.rem_euclid(360.0) as f32).to_radians(),
        pitch: (pitch as f32).to_radians(),
        zoom: (1.0 / magnify) as f32,
        pan: [0.0; 2],
    };
    let model = drawn(m, &faces, &skin, side as usize, orbit)?;
    let mut sheet = Sheet::new(side, side);
    sheet.picture(&model, 0, 0, Zoom::Up(1), backdrop);
    let magnified = if magnify == 1.0 { String::new() } else { format!(", {magnify} times closer") };
    let text =
        format!("The model wearing the picture, from yaw {yaw}, pitch {pitch}{magnified}, {side} x {side}{shown}");
    Ok(Reply { text, images: vec![sheet.png()?], step: None })
}
