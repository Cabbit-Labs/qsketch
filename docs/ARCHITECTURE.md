# Architecture

qsketch is split into two crates with a hard boundary between them (plus
one small Windows-only shell extension):

- **`crates/qsketch-core`** — the headless document model: the tiled raster
  store, blend modes and compositor, the brush/stroke engine, selection
  masks, undo history, whole-document operations, clipboard data and the
  `.qsk`/image file formats. Nothing here depends on a GUI toolkit, and it
  has its own unit test suite (see the `#[cfg(test)]` modules in each file).
- **`crates/qsketch-app`** — the `egui`/`eframe`/`wgpu` desktop application:
  window/app lifecycle, the dockable workspace, panels, tools, tablet input
  and the canvas renderer. It depends on `qsketch-core` for everything
  document-related. `qsketch --thumbnail in.qsk out.png size` is a
  headless entry point in the same binary (`thumbnail.rs`) that Linux file
  managers run through the freedesktop thumbnailer the tarball installs.
- **`crates/qsketch-mcp`** — the Model Context Protocol server behind
  `qsketch --mcp`. It depends on `qsketch-core`, and on `qsketch-3d` to read a
  model; see [The MCP server](#the-mcp-server).
- **`crates/qsketch-thumb`** — the Windows Explorer thumbnail provider, an
  in-process COM server (`IInitializeWithStream` + `IThumbnailProvider`)
  built as `qsketch_thumb.dll` with the `thumb` profile. It reads only the
  ZIP central directory and `preview.png` of a `.qsk` and hands the shell a
  premultiplied DIB. It depends on neither crate (a `.qsk` is a plain ZIP)
  and must import system DLLs only, since Explorer's surrogate process does
  not search the install directory; `scripts/build-windows.sh` checks that.

```mermaid
graph TD
    subgraph qsketch-app
        Tools["tools/ (ToolKind, CanvasEvent, sessions)"]
        Canvas["canvas/ (input routing + wgpu renderer)"]
        Panels["panels/ (Layers, History, Color, ...)"]
        Workspace["workspace.rs (egui_dock)"]
        Actions["actions.rs (Action, Keymap)"]
        Settings["settings.rs (Settings, TOML)"]
        Tablet["tablet.rs (octotablet)"]
    end
    subgraph qsketch-core
        Document["document.rs (DocState, Document, History)"]
        Raster["raster.rs (tiled COW RGBA8)"]
        Brush["brush.rs (StrokeEngine)"]
        Composite["composite.rs (TileSet, Composite)"]
        Mask["mask.rs (selections)"]
        Ops["ops.rs (resize/flip/fill/adjust/...)"]
        Anim["anim.rs (frames, cels, tags, onion)"]
        Io["io/qsk.rs, io/ase.rs, io/anim_io.rs, io/image_io.rs"]
    end
    Tools --> Document
    Tools --> Brush
    Tools --> Mask
    Tools --> Ops
    Canvas --> Composite
    Canvas --> Tablet
    Panels --> Document
    Workspace --> Panels
    Actions --> Tools
    Settings --> Actions
    Document --> Raster
    Document --> Composite
    Document --> Anim
    Anim --> Composite
    Composite --> Raster
    Brush --> Raster
    Ops --> Raster
    Io --> Raster
    Io --> Mask
```

## The tiled, copy-on-write raster

A layer's pixels live in a [`Raster`](../crates/qsketch-core/src/raster.rs)
(`crates/qsketch-core/src/raster.rs`): a fixed-size grid of `64x64`
straight-alpha RGBA8 tiles (`TILE = 64`, see `raster.rs`), each an
`Option<Arc<Tile>>`. An empty tile is simply `None`, so sparse layers cost
almost nothing. Cloning a `Raster` clones the `Vec` of `Arc` pointers, an
O(tile-count) but allocation-cheap operation; mutating a tile goes through
`Arc::make_mut`, which copies that one 16 KiB tile the first time it's
touched after a clone and reuses it afterward (`Raster::tile_mut`,
`Raster::tile_ptr_eq`).

This is what makes undo affordable: a [`DocState`](../crates/qsketch-core/src/document.rs)
snapshot (the whole layer stack, at a point in time) is just a shallow clone,
and [`History`](../crates/qsketch-core/src/history.rs) is a plain `Vec` of
these snapshots with a cursor (`history.rs`, capped at `Settings::undo_limit`,
default 100, minimum 2). Only the tiles a stroke actually touched are ever
physically duplicated; everything else in the snapshot is a pointer copy.
`document::dirty_between()` compares two `DocState`s tile-by-tile via
`Raster::tile_ptr_eq` to find exactly which tiles changed across an
undo/redo jump, so only those need recompositing.

```mermaid
sequenceDiagram
    participant User
    participant Tool as Tool (StrokeEngine)
    participant Working as Document::working (DocState)
    participant Hist as History
    participant Comp as Composite

    User->>Tool: pointer drag samples
    Tool->>Working: Raster::tile_mut (COW touches N tiles)
    Tool->>Working: mark_dirty_rect(stroke bbox)
    User->>Tool: pointer up
    Tool->>Hist: Document::commit("Brush") -> push(state.clone())
    Note over Hist: clone is cheap: only touched tiles are<br/>physically new, rest are Arc pointer copies
    Working->>Comp: update_composite() recomposites dirty tiles only
```

## Straight alpha vs. premultiplied

Layer storage and every editing operation in `raster.rs`/`brush.rs`/`ops.rs`
work in **straight alpha** — it is exact for arbitrary-precision blending
math and is what gets written to layer PNGs in `.qsk` files. The
[`Composite`](../crates/qsketch-core/src/composite.rs) that the layer stack
compositor produces, however, is **premultiplied** RGBA8 (`Composite::update`
in `composite.rs`): it's what the GPU wants for a single, correct
alpha-blend against the checkerboard with no separate "unmultiply" step in
the shader. `Composite::to_rgba_straight()` converts back to straight alpha
for export/thumbnails; `Composite::to_rgba_premul()` is the raw GPU-ready
buffer.

Compositing itself (`composite::composite_tile_straight`) walks the visible
layer stack bottom-to-top per 64x64 tile, applying each layer's `BlendMode`
(`blend.rs`; 20 modes, matching the W3C compositing spec and Photoshop for
the shared ones, including the four non-separable Hue/Saturation/Color/
Luminosity modes) and opacity, with a fast path for `Normal`-mode fully
opaque layers. Clipping masks (`LayerProps::clipped`) look up the alpha of
the nearest non-clipped layer below as an extra alpha multiplier.

## Brush engine: flow vs. opacity, coverage, pressure

[`StrokeEngine`](../crates/qsketch-core/src/brush.rs) (`brush.rs`)
implements Photoshop stroke semantics: **flow** is how much paint each
individual dab deposits, and **opacity** is a hard cap on how much a whole
stroke can build up, no matter how many overlapping dabs land on a pixel.
This is tracked with a per-stroke **coverage buffer** — one `f32` per pixel
per touched tile (`StrokeEngine::coverage: HashMap<tile_index, Box<[f32;
TILE_PX]>>`) — accumulated as each dab lands:

```rust
*c += alpha * fall * (1.0 - *c);   // brush.rs, StrokeEngine::dab
```

so coverage saturates toward 1.0 but never exceeds it within one stroke.
`StrokeEngine::apply()` then recomputes each touched pixel from the
**original** (pre-stroke) layer content plus `coverage * opacity`, rather
than blending onto the mutating layer directly — this is why overlapping
dabs in one stroke never build past the opacity cap, and why alpha-locked or
selection-masked painting can be computed as one pass over `(original,
coverage, selection)` instead of accumulating rounding error dab by dab.

Dab spacing is a fraction of brush diameter (`BrushSettings::spacing`);
`StrokeEngine::extend()` walks the input polyline in `spacing_px()`
increments, interpolating position and pressure between samples so fast
mouse/pen motion doesn't leave gaps. Position is exponentially smoothed
(`BrushSettings::smoothing`) before dabbing. Pressure feeds two independent
curves controlled by `pressure_size`/`pressure_opacity`: `radius_for()` scales
the dab radius between `min_size` and full size, and `alpha_for()` scales
flow by pressure. A separate, global pressure-response curve
(`brush::pressure_curve`, exponent from `TabletSettings::pressure_gamma`) is
applied earlier, in the app layer, before samples ever reach `StrokeEngine`.

Dab falloff (`brush::falloff`) gives a 1px anti-aliased rim at the brush
radius and a `hardness`-controlled smoothstep transition inside it; brushes
with `antialias: false` (e.g. the "Pixel" preset) instead get a hard 0/1 cutoff
for Aseprite-style crisp pixels.

Placing a dab and writing pixels are separate steps. `dab()` only adds to
the per-tile coverage (and color) buffers and grows a pending rect;
`flush()` then rewrites the pending rect from the stroke's `original`
snapshot plus the coverage, once. `extend()` flushes after every sample;
the app calls `extend_deferred()` for strokes onto layer pixels and flushes
once per frame (`tools::paint::flush_pending`, called by the canvas after
the frame's input), so several tablet samples per frame cost one pass over
their pixels. Both steps work tile by tile: dabs covering at least
128 × 128 px fill their tiles' coverage and write their tiles on rayon's
thread pool (`Raster::par_tiles_mut`), smaller ones stay on the UI thread.
Coverage for a pixel depends only on that pixel, so the result is identical
to the serial engine (a test paints the same stroke both ways). Smudge dabs
read what is under them and are always written at once.

## Compositor: dirty tiles → GPU tile uploads

[`TileSet`](../crates/qsketch-core/src/composite.rs) is a bitset over tile
coordinates. Anything that touches pixels — a stroke, a fill, a selection
change, undo/redo — marks the affected tiles dirty on the live
[`Document`](../crates/qsketch-core/src/document.rs) (`mark_dirty_rect`/
`mark_dirty_tiles`/`mark_all_dirty`). `Document::update_composite()` drains
that dirty set and recomposites only those tiles, in parallel across tiles
via `rayon` (`Composite::update`), returning the `TileSet` that actually
changed.

On the app side, `canvas/mod.rs::show()` calls `update_composite()` once per
frame per visible document, then walks the returned dirty set (or every tile,
if the GPU texture was just (re)created or resized —
`render::needs_full_upload`) and builds a list of `TileUpload { tx, ty, data
}` records. These become one `egui_wgpu::Callback` (`canvas/render.rs`)
whose `prepare()` writes each 64x64 tile straight into the document's GPU
texture with `queue.write_texture`, and whose `paint()` draws a single
full-screen quad sampling that texture (`canvas/shader.wgsl`). The shader
maps each output pixel back into document space (inverse of pan/zoom/
rotation/flip), samples the premultiplied texture, and blends it over a
screen-space checkerboard — plus an optional 1px pixel grid above a
configurable zoom threshold.

```mermaid
graph LR
    A["Stroke / fill / undo"] -->|mark_dirty_*| B[Document.dirty: TileSet]
    B -->|update_composite, rayon par_iter| C["Composite (premultiplied tiles)"]
    C -->|dirty tiles only, or all if texture (re)created| D["Vec&lt;TileUpload&gt;"]
    D -->|queue.write_texture per 64x64 tile| E["wgpu Texture (per document)"]
    E -->|shader.wgsl fs_main: inverse view transform + sample| F[Screen]
```

## Input pipeline: pointer/touch → CanvasEvent → tools

`canvas/mod.rs::show()` is the single entry point for canvas input. Each
frame it drains `egui`'s raw input events for the canvas's `Sense::click_and_drag`
response and turns them into a small event enum,
[`CanvasEvent`](../crates/qsketch-app/src/tools/mod.rs) (`Press`/`Drag`/
`Release`/`Hover`/`DoubleClick`/`Cancel`), each carrying a `CanvasInput`
(document-space position, screen position, curved pressure, modifiers,
button). `tools::handle()` routes the event to the active tool's handler
based on `ToolKind` (paint/shape/marquee/lasso/wand/move/crop/eyedropper/
fill/gradient/zoom/hand/rotate), which may start, continue or finish a
`ToolSession` (e.g. `Stroke { engine: StrokeEngine, .. }` for brush/pencil/
erasers).

Pressure arrives from one of two sources:

- **Native pen/touch events**: `egui::Event::Touch { force, .. }` carries a
  0..=1 force value from winit; `canvas/mod.rs` stores it on `state.pen` when
  the dedicated tablet backend isn't active.
- **The optional [`octotablet`](../crates/qsketch-app/src/tablet.rs) backend**
  (`tablet.rs`, `TabletSettings::use_octotablet`, off by default): a
  dedicated `octotablet::Manager` built from the window's raw handles, pumped
  once per frame (`Tablet::pump`). It reports proximity, contact, tilt and
  per-sample pressure through its own event stream (Windows Ink
  RealTimeStylus, Wayland tablet-v2), and — unlike touch-force — can tell a
  stylus's eraser tip from its writing tip
  (`TabletSettings::eraser_tip_switches_tool` temporarily swaps in the Eraser
  tool while the eraser tip is in contact). Samples collected this way are
  queued (`state.tablet_samples`) and replayed as `CanvasEvent::Drag` after
  the normal per-frame event loop, so a fast flick that produced several
  tablet samples in one frame still turns into several dabs, not one.

Either way, raw pressure passes through `AppState::curve_pressure()` (the
`pressure_gamma`/`min_pressure` curve from `TabletSettings`) before reaching
`CanvasInput::pressure` and, downstream, `StrokeEngine`.

## The action/keymap registry

Every user-invokable command — menu items and tool selection alike — is
declared once via the `actions!` macro in
[`actions.rs`](../crates/qsketch-app/src/actions.rs), which generates the
`Action` enum together with its label, `Category` (for menu placement) and
default shortcut string(s). A [`Keymap`](../crates/qsketch-app/src/actions.rs)
resolves key presses to actions (`Keymap::lookup`, preferring the most
specific modifier match), starts from `Action::default_shortcuts()` and is
overridden per-user from `Settings::shortcuts` (an `action id → shortcut
strings` map persisted in `settings.toml`); `Keymap::overrides()` computes
the diff against defaults so only actually-changed bindings are persisted.
See [`docs/SHORTCUTS.md`](SHORTCUTS.md) for the full generated table.

## Settings persistence

[`Settings`](../crates/qsketch-app/src/settings.rs) (`settings.rs`) is one
`serde`-derived struct (general/UI/canvas/tablet/paint sub-structs, keymap
overrides, and the serialized dock layout) round-tripped as TOML via the
`toml` crate. `Settings::path()` resolves the file through
`directories::ProjectDirs::from("dev", "cabbit-labs", "qSketch")`'s
`config_dir()` (see the README for the exact per-platform paths).
`Settings::save()` writes to a `.toml.tmp` sibling and renames it into place
to avoid a torn write; `Settings::sanitize()` clamps out-of-range values
after loading (e.g. a hand-edited or older-version file) instead of failing
to start.

## Animation: frames, cels and onion skins

[`anim.rs`](../crates/qsketch-core/src/anim.rs) adds frames without
touching the hundreds of places that work on `Layer::raster`. A
`DocState` has `frames` (durations), the current `frame` and `tags`; every
pixel layer has one `Cel` per frame, which either owns a `Raster` or links
to the cel of another frame (the owner) so several frames show, and edit,
one picture. `Layer::raster` is always the *current* frame's picture: the
brush engine, filters, selections, layer styles and the compositor keep
reading and writing it as before. `DocState::sync_cels` copies `raster`
into the current frame's owner cel (a vector of shared tile pointers, so it
costs nothing) and runs at every `Document::commit` and before a frame
change; `load_cels` then swaps the new frame's picture into `raster`.
Groups, adjustment and tilemap layers are static (no cels), and a
one-frame document keeps the cel lists empty. Whole-canvas operations in
`ops.rs` go through `transform_frames`, which maps every owned cel, not
just the visible one. Undo and redo restore a snapshot that carries every
frame and then re-select the frame the user was on, as they re-select the
active layer; `dirty_between` treats a frame change as a full redraw.

Onion skins are composited rather than overlaid: `Document::refresh_onion`
(called by the canvas before `update_composite`, never during playback)
renders the nearby frames with `anim::render_onion_frame` — a clone of the
state with the static layers and the cels shared with the current frame
hidden, flattened in parallel — caches them per frame against the history
id, a view revision bumped by visibility toggles and the set of layers
shown, and hands `Composite::onion` a list of tinted, faded pictures that
`Composite::update` blends under (or over) the layers of each dirty tile.
Exports and timelapse snapshots render frames without them.

In the app, [`anim.rs`](../crates/qsketch-app/src/anim.rs) owns playback
(a `Playback` advanced once per UI frame by real elapsed time, honoring
tag directions and repeat counts, which stops when a stroke starts), the
frame / cel / tag commands behind the Animation menu, and the import and
export jobs, which render on a background thread with a progress bar.
[`panels/timeline.rs`](../crates/qsketch-app/src/panels/timeline.rs) paints
its grid by hand inside a `ScrollArea` with the frame header and the layer
column drawn at the viewport's edges (so they stay put while the cells
scroll) and resolves pointer positions to frames, tags, layers and cels
itself; the work a click asks for is queued as closures and run after the
painter is released.

## Inputs keep their size

A rule of thumb for every panel, toolbar and dialog (2026-11-17): a field, a dropdown, a slider's value, a list row or a label is
as wide as the layout gives it, never as wide as its text, and changes size only when the user resizes what holds it. Text that does
not fit scrolls while it is typed and ends in an ellipsis when shown, with its whole text on hover; a long list scrolls.

egui does the opposite by default: a dropdown grows to its chosen text, a number to its digits (the toolbar's "Size 8 px" became
"Size 275 px" and pushed everything after it along), and painted names run on under whatever is beside them. So inputs go through
[`qsketch_ui::fields`](../crates/qsketch-ui/src/fields.rs) (re-exported as `crate::ui::fields`), which reserves each input's
rectangle before drawing it and clips to it:

- `number` / `number_as` / `range_width`: a number field as wide as its widest value prints (both ends of its range with its prefix
  and suffix, or a sample such as `"x -88888.8"` when it has no range), so it never needs cutting.
- `slider` / `slider_as`: the look's track plus a value box of that kind, and room for a `.text()` label.
- `text` / `text_edit`: a one-line field of a set width; longer text scrolls inside it.
- `combo`: a dropdown of a set width, its chosen text and its list's rows cut with an ellipsis.
- `pick` / `label`: a list row or label of a set width, cut with an ellipsis; `elide` lays out text a painter draws (layer names,
  the timeline's names and tags) cut to a width.

The shared widgets (`ui::widgets::param`, `percent_slider`, `labeled_slider`) already follow it, so a new control built on them does.

## The dock workspace

[`Workspace`](../crates/qsketch-app/src/workspace.rs) wraps `egui_dock`'s
`DockState<PanelKind>`. `PanelKind` distinguishes the singleton panels
(Tools, Layers, History, Color, Swatches, Palette, Navigator, Brushes, Info,
Reference, Tileset, Timeline, Home)
from `PanelKind::Document(DocId)`, one tab per open document. The
`TabViewer` impl (`workspace.rs::Viewer`) dispatches each tab's `ui()` to the
matching module under `panels/` (or `canvas::show()` for documents), routes
document-tab closes through `AppState::close_doc_requests` so unsaved-changes
prompts can intercept them. Home and the documents share the canvas area;
when the last of them leaves the main window, `PanelKind::Backdrop` takes
the tab's place (`Workspace::keep_center`, `take_center_tab`), or egui_dock
would give the area to the panels around it. It draws the pattern in
`ui/backdrop.rs` over its own tab bar, and goes when a tab comes back. The active
document (`AppState::active_doc`, what Layers, History and the menus act
on) follows the dock's focused leaf, except that a canvas that is pressed
or drawn on wins: it posts `AppState::focus_doc_request`, and the workspace
moves the dock focus to that document's leaf after the frame. egui_dock only
focuses a leaf on a click, never on a drag, so without this a stroke that
started on an unfocused document would edit it while the panels kept
showing another one. The layout —
including floating panel windows — is serialized to JSON
(`Workspace::to_json`, stripping document tabs, which never survive a
restart) and stored in `Settings::layout`.

## The MCP server

`qsketch --mcp` (`main.rs`, before any of the window's setup) hands standard
input and output to `qsketch_mcp::serve`: JSON-RPC, one line a message.

- [`lib.rs`](../crates/qsketch-mcp/src/lib.rs) is the protocol;
  [`tools.rs`](../crates/qsketch-mcp/src/tools.rs) the tools and their
  schemas, with those that know about pixel art (shading, patterns, stamps,
  pixel fonts, the check) in
  [`tools/art.rs`](../crates/qsketch-mcp/src/tools/art.rs); [`render.rs`](../crates/qsketch-mcp/src/render.rs) the enlarged
  pictures and their grid; [`filters.rs`](../crates/qsketch-mcp/src/filters.rs)
  the filters by name; [`guide.md`](../crates/qsketch-mcp/src/guide.md) what an
  agent is told (its first paragraph on connecting).
- The other files in [`tools/`](../crates/qsketch-mcp/src/tools): `cover.rs`
  works out how much of each pixel a shape covers, for every soft edge;
  `stroke.rs` drives core's brush engine; `scatter.rs` has the wear tools;
  `seamless.rs` the filters that wrap and `mend_seam`; `looks.rs` masks,
  adjustment layers and effects (`mask` `paint` swaps the mask in as a layer of
  grays, runs the drawing tools on it, and takes it back); `model.rs` the
  attached model, which is in the session, outside the document and its undo,
  with the UV coverage and a small software rasterizer for previews.
- [`session.rs`](../crates/qsketch-mcp/src/session.rs) holds the one
  `Document`. `Session::call` keeps the `DocState` from before (a cheap
  clone), runs the tool, and commits one history step, or puts the state back
  when the tool fails or panics.

**Not built: a tool that shows the work in a running window.**
[`single_instance.rs`](../crates/qsketch-app/src/single_instance.rs) already
gives a way in: a loopback socket (its port and token in `instance.lock` in the
config folder) that takes file paths, one a line, and answers one byte. A path
that is already open only has its tab brought to the front, so a saved change
does not show. A `window` tool would need:

- a message that has the window take a file's new content into the document it
  has open, as one undo step;
- a message that hands back the window's document, unsaved changes by hand
  included, which takes answers longer than one byte;
- a refusal while there are such changes, until they are pulled or it is
  forced;
- a trait passed to `serve` for the app to implement, so that `qsketch-mcp`
  stays free of the window's code (Resin's server does it this way).
