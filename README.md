# qsketch

A fast sketching, painting, pixel-art and animation app for the desktop, with
a workflow familiar from Photoshop and Aseprite. Written from scratch in Rust
on `egui` and `wgpu`, so strokes stay responsive on large canvases, with
stylus pressure (Windows Ink, WinTab, Wayland) and a fully remappable
keyboard.

![qsketch](docs/screenshot-main.png)

## Features

**Painting**
- Brush engine with separate flow and opacity, pressure curves, twenty-two
  presets (nine for rust, old paint, dirt and rock: [docs/BRUSHES.md](docs/BRUSHES.md)),
  and brush tips imported from PNG, GIMP (`.gbr`, `.gih`) and
  Photoshop (`.abr`) files.
- Smudge, Clone Stamp, Liquify, symmetry (mirror or radial) and stroke
  stabilizers. Shift+click draws straight lines.
- Stylus pressure out of the box; tilt and the eraser tip with the optional
  `octotablet` backend.

**Layers and editing**
- 20 blend modes, groups, clipping masks, alpha lock, layer masks, adjustment
  layers, and layer styles (shadow, glow, stroke, color overlay).
- Smart objects that transform without losing quality, editable text layers,
  shape layers, and Trace to Vector with SVG export.
- Selections (rectangle, ellipse, lasso, polygon, magic wand, selection
  brush) with the usual Modify commands, and Free Transform with deform and
  warp.
- 43 filters with live preview, plus an experimental set.
- A linear undo history you can jump around in, rulers and guides, and a
  reference panel.

**Pixel art**
- A document palette with ramps, presets and import from common palette
  files. Lock it for indexed color; Index Colors converts with optional
  dither.
- Pixel-perfect pencil and pixel eraser, shading and dither inks, snap to grid, tiled preview,
  RotSprite rotation, non-square pixels.
- Tilemap layers, tileset export, and a Slice tool for 9-slice UI parts.

**Animation**
- Frame animation in an Aseprite-style Timeline: cels, tags, onion skins,
  and import from GIF, APNG, image sequences and sprite sheets.
- Skeletal animation with the Bone tool and Rig panel: bones, two-bone IK,
  weighted meshes, gear drives, skins, a dopesheet and curve graph, and
  crossfades between animations. Bake it to frames, or export a rig for
  games ([`docs/RIG_FORMAT.md`](docs/RIG_FORMAT.md)) with a reference
  JavaScript runtime in [`examples/rig-player`](examples/rig-player).
- Export as GIF, APNG, PNG sequence, sprite sheet with JSON, or MP4 / WebM
  through ffmpeg. Timelapse recording of a document as you paint.

**3D models (experimental)**
- The Model panel shows a `.glb` wearing the document as its texture, live as
  you paint. It finds the model's parts, limits painting to one of them, and
  can lay a scattered texture out again part by part
  ([`docs/Q3D.md`](docs/Q3D.md)).

**Files**
- `.qsk`, the native format: a plain ZIP of PNGs plus a JSON manifest
  ([`docs/FILE_FORMAT.md`](docs/FILE_FORMAT.md)).
- Opens and saves Photoshop `.psd` and Aseprite `.ase` / `.aseprite`; opens
  PaintTool SAI 2 `.sai2`.
- Saves PNG, JPEG, WebP, BMP, TGA and TIFF, and says what each format drops
  before it writes.
- Autosave with crash recovery, and previous versions of saved files.

**Interface**
- Dockable panels with SAI 2, Photoshop and Aseprite-style layouts, four
  themes plus a custom palette, and two documents side by side.
- Every command can be rebound
  ([`docs/SHORTCUTS.md`](docs/SHORTCUTS.md) lists the defaults).
- Draw together over [Leyline](https://github.com/mayathegreat/leyline)
  ([`docs/SHARING.md`](docs/SHARING.md)).

## Install

Download from the
[Releases](https://github.com/Cabbit-Labs/qsketch/releases) page.

**Windows:** run `qsketch-<version>-setup.exe`, or unzip
`qsketch-<version>-windows-portable.zip` anywhere. The installer adds the
`.qsk` file association and Explorer thumbnails; portable users can turn the
thumbnails on under Preferences ▸ General ▸ Explorer.

**Linux:**

```sh
tar xzf qsketch-*-linux-x86_64.tar.gz
cd qsketch-*-linux-x86_64
./install.sh          # installs into ~/.local, or a prefix you pass
```

This also registers the `.qsk` file type and a thumbnailer for file managers.

**Updates:** qsketch can update itself from a signed manifest. Enter the
manifest URL your distributor gives you under Preferences ▸ General ▸
Updates; without one, get new versions from the Releases page. Maintainers:
see [`docs/RELEASING.md`](docs/RELEASING.md).

## Build from source

```sh
git clone https://github.com/Cabbit-Labs/qsketch.git
cd qsketch
cargo run --release -p qsketch
```

On Debian or Ubuntu, install the build dependencies first:

```sh
sudo apt-get install libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev pkg-config
```

On Windows, build with the MSVC toolchain. `scripts/build-windows.sh`
cross-compiles from Linux and packages the installer and portable ZIP (it
needs mingw-w64 and `makensis`).

## Getting started

qsketch opens on a Home tab: create a document or open a file. Tools are on
the left; Color, Layers, History and the other panels are on the right. Drag
any panel's tab to float or re-dock it, and use Window ▸ Workspace to switch
layouts or reset them. Home can be closed like any other tab; Window ▸ Home
brings it back.

If pen pressure isn't registering, check Edit ▸ Preferences ▸ Tablet & Pen.

## Agents (MCP)

`qsketch --mcp` is a [Model Context Protocol](https://modelcontextprotocol.io)
server (`crates/qsketch-mcp`): an agent such as Claude Code draws precise 2D
art through tools, looks at it and refines it, with no window. It is for pixel
art, sprite sheets, tiles, palettes, textures, edits to many layers or frames,
and file conversion. To give it to Claude Code everywhere (this repository's
`.mcp.json` already does, for sessions started here):

```sh
claude mcp add --scope user qsketch -- qsketch --mcp
```

Any other MCP client: the command `qsketch`, the argument `--mcp`.
`cargo build -p qsketch-mcp` builds the same server alone, with none of the
window's code.

- **One document in memory**, whole pixels, (0, 0) at the top left, y down.
  Layers go by name (`shadow *` for many), frames count from 1, colors are
  `#rrggbb`, a name, or a letter of the palette (`a` is its first color).
- **Drawing:** `draw_pixels` (rows of palette letters, or coordinates),
  `draw_shape` (tapering curves too), `fill` (gradients, dithers, bricks,
  noise, scatter), `draw_text` (two pixel fonts), `stamp` (copies, flipped or
  recolored), `set_palette`, `select`, `transform`, `canvas`, `apply_filter`
  (the app's filters, and a hard one-pixel outline). `draw_shape` with
  `smooth: true` draws anti-aliased shapes at fractions of a pixel.
- **Brushes:** `stroke` paints with the app's own brushes (paint, erase, smudge,
  blur) along one path or many, with pressure or taper, the same each time from
  a `seed`.
- **Wear:** `scatter` lays chips, stains, scratches, stitches or copies of a
  piece over a surface in one call, evenly or gathering toward edges and rims;
  `ragged_edge` rubs, frays or tears an edge.
- **Shading:** `shade` lights a flat shape as a round form or a bevel, from a
  side, in a ramp of palette colors.
- **Structure:** `add_layer`, `set_layer`, `arrange_layers`, `frames`.
- **Looks that can be changed later:** layer masks (`mask`, painted with the
  drawing tools), adjustment layers and layer effects (`add_layer`,
  `set_layer`).
- **Seamless textures:** `apply_filter` with `wrap: true` has blurs, sharpening
  and the like read round the canvas's edges; `mend_seam` makes opposite sides
  meet.
- **Textures for a model:** `model` attaches a `.glb`. `render` then draws its
  faces' edges over the texture (`uv`) or shows the model wearing it from any
  side (`view: "model"`), and `select` picks the pixels of a part. The `.glb`
  is not written, and the palette regions of a Resin texture are not enforced
  as they are in the window.
- **Looking:** `render` answers with a PNG, enlarged, with an optional numbered
  grid, as a silhouette or in grays, or with the frames before and after behind
  it; `scene` and `read_pixels` answer in words and letters. `check_art` lists
  lone pixels, doubled lines, near misses in symmetry and the like, by place.
- **Files:** `new_document`, `open_document`, `save_document` (`.qsk`, `.ase`,
  `.psd`), `export` (pictures, animations, sheets, tilesets, palettes). A file
  the session did not open or write is not replaced unless told to.
- **Working:** `history` (undo, redo, checkpoints), `batch` (many calls as one
  step, all or none), `guide` (conventions, recipes and advice, from
  `crates/qsketch-mcp/src/guide.md`).
- A tool that fails changes nothing and says what would be right.

Not included: text layers, slices, tilemaps and skeletons (files that have them
keep them). The server does not reach a running window either; what that would
take is in
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md#the-mcp-server). Checked on
Linux; not yet checked on Windows.

## Settings

Preferences, brush presets, swatches, shortcuts and the panel layout are kept
in one TOML file:

| Platform | Path |
| --- | --- |
| Windows | `%APPDATA%\cabbit-labs\qSketch\config\settings.toml` |
| Linux | `~/.config/qsketch/settings.toml` |
| macOS | `~/Library/Application Support/dev.cabbit-labs.qSketch/settings.toml` |

macOS is not packaged for release yet.

## Documentation

- [`docs/SHORTCUTS.md`](docs/SHORTCUTS.md): every action and its default key.
- [`docs/FILE_FORMAT.md`](docs/FILE_FORMAT.md): the `.qsk` container.
- [`docs/RIG_FORMAT.md`](docs/RIG_FORMAT.md): the rig export for games.
- [`docs/SHARING.md`](docs/SHARING.md): drawing together over Leyline.
- [`docs/Q3D.md`](docs/Q3D.md): painting textures with the 3D model beside you.
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): how the crates, raster
  engine and renderer fit together.
- [`docs/ROADMAP.md`](docs/ROADMAP.md): what has shipped and what hasn't.
- [`docs/RELEASING.md`](docs/RELEASING.md): cutting a signed release.
- [`CONTRIBUTING.md`](CONTRIBUTING.md): dev setup and how to add tools,
  actions and panels.
- [`CHANGELOG.md`](CHANGELOG.md): what changed in each release.

## License

Dual-licensed under either the [MIT License](LICENSE-MIT) or the
[Apache License, Version 2.0](LICENSE-APACHE), at your option.

## Credits

- [`egui`](https://github.com/emilk/egui) and `eframe`: the UI framework.
- [`wgpu`](https://github.com/gfx-rs/wgpu): the GPU renderer.
- [`egui_dock`](https://crates.io/crates/egui_dock): the dockable workspace.
- [Phosphor Icons](https://phosphoricons.com/) (MIT): the icons.
- [visioncortex](https://github.com/visioncortex/visioncortex) and
  [VTracer](https://github.com/visioncortex/vtracer): image tracing;
  [tiny-skia](https://github.com/linebender/tiny-skia): drawing the traced
  shapes.
- [libsai](https://github.com/Wunkolo/libsai) and the
  [Photopea SAI2 specification](https://github.com/photopea/SAI2-specification):
  the basis of the `.sai2` reader.
- [`octotablet`](https://crates.io/crates/octotablet): the optional tablet
  backend.

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for license details.
