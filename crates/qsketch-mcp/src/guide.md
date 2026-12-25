qSketch is a painting and pixel-art app. This server holds one document in memory and gives you tools to draw in it exactly, look at it and refine it; nothing needs a window. It is for precise work: sprites, icons, tiles, sprite sheets, palettes, textures, edits to many layers or frames, and turning one file format into another. Work in a loop: draw a little, `render`, read the picture, fix what is off, repeat. Coordinates are whole pixels: (0, 0) is the top left one, x goes right, y goes down. Colors are `"#rrggbb"`, a name, or a letter of the document's palette. Layers go by name. Every tool answers in words what it changed; a tool that fails changes nothing and says what would be right. `history` undoes. `save_document` writes a `.qsk` the qSketch app opens; `export` writes a `.png` and other pictures. Call `guide` for recipes and advice before a first picture.

## Conventions

- **Pixels.** (0, 0) is the top left pixel. A rectangle is `[x, y, width, height]`: `[2, 3, 4, 1]` is the pixels x 2 to 5 of row 3. A line from `[2, 3]` to `[5, 3]` draws both ends, four pixels.
- **Colors.** `"#rrggbb"`, `"#rrggbbaa"`, a name (`"red"`), `"transparent"`, or the palette's: its letters are `a` to `z` then `A` to `Z`, in the palette's order, and a number is an index from 0. `set_palette` with nothing given lists them.
- **Rows of letters.** `draw_pixels` with `rows` draws a block as text. A letter is the palette's color, or what `key` says it is. `.` or a space leaves the pixel as it is; `_` clears it. `read_pixels` writes the same rows back.
- **Drawing sets pixels.** A color replaces what is there, its transparency with it; nothing is blended. For a glaze, draw on a layer of its own and set the layer's `opacity` or `blend`.
- **Layers** go by name, or by the id `scene` shows. A `*` in a name stands for anything. A tool with no layer named works on the active one: the last added, unless `set_layer` with `active` says otherwise.
- **Frames** count from 1, as in the app's Timeline. A tool with no `frame` works on the one being shown; `"all"`, a list, or a tag's name reaches several at once.
- **A selection** limits every edit to its pixels until `select` `"none"`.
- **Angles** are degrees, clockwise.
- **One undo step** for each edit, and for each `batch`.

## Workflow

1. **Size and palette first.** `new_document` with the real size (16, 24, 32, 48 or 64 for a sprite) and a `palette`: a preset or your own 6 to 16 colors.
2. **Silhouette.** One layer, one mid color. `draw_shape` for the masses, or `draw_pixels` with `rows`. `render` and look: can you tell what it is from the shape alone?
3. **Details on layers of their own**, by name (`body`, `face`, `sword`), so each can be redone without the others.
4. **Shade** with the base finished: `shade` gives each flat part form by where the light falls; then mend by hand. `set_layer` `alpha_locked` keeps drawing inside the shape, or `add_layer` with `clipped` above it.
5. **`render` often**, with `grid` when places matter: it numbers the edges, so you can read a coordinate off the picture. `region` looks closer; `look: "silhouette"` shows whether the shape reads by itself.
6. **`check_art`** before you call it done: it lists lone pixels, doubled lines, near misses in symmetry and colors too alike, with their places. Judge each: an eye is a lone pixel too.
7. **`save_document`** as `.qsk` to keep the layers, then `export`.

`read_pixels` settles what a picture leaves unsure. `batch` runs a list of calls as one step, all or none: end it with a `render`. `history` with `checkpoint` before an experiment costs nothing.

## Recipes

**A small sprite.** `new_document` size `[16, 16]`, palette `["#1a1c2c", "#b13e53", "#ef7d57", "#ffcd75"]`. Draw half of it and mirror it: `draw_pixels` with `rows` and `mirror: "x"`. Then an outline: `apply_filter` `pixel_outline` with the darkest color. Leave a pixel free round the sprite for it.

**Form.** Draw one part flat, on its own layer: `draw_shape` `ellipse`, then `shade` with `colors` of 3 or 4 from the palette, darkest first. A disc becomes a ball, a bar a pipe, a blob a slime. Separate pieces are shaded separately. `form: "bevel"` for blocks, buttons and tiles. When parts share a layer, `only` shades one color. Shade before the outline, and keep `light` the same everywhere.

**A tail, hair, a horn, a blade.** `draw_shape` `curve` through 3 to 5 points, with `width` 4 and `end_width` 1.

**Painted strokes** (a texture, concept art). `stroke` paints with the app's brushes: `points` for one path, `strokes` for dozens at once (scratches, fur, grain), `taper: [0, 0.6]` for tails, `brush` "Soft Round" for shading, "Chalk", "Charcoal", "Dry Bristle" or "Spatter" for grain. `texture`, `texture_scale` and `texture_depth` make any brush paint through one of the app's grains: one wide "Soft Round" stroke with `texture: "Canvas"` lays it over a whole panel. Put them on a `clipped` layer to stay inside a shape, and set the layer's `opacity` or `blend` for a glaze. The same `seed` paints the same picture again.

**Rust, old paint, dirt and rock.** Brushes made for it: "Rust Bloom" (three coats with the same `seed`: dark oxide, the rust a little smaller, a near-black heart at half the `size`), "Flaked Paint" and "Paint Chips", "Grime Wash" on a `multiply` layer, "Rain Streaks" (across the wall, under a sill), "Stone Grain" and "Strata" over a whole rock face (dark first, then lighter with another `texture_scale`), "Stone Pits" (dark, then light one pixel up and left), "Lichen" in sparse dabs. For a sheet of rust whose coats follow each other exactly: `apply_filter` `clouds` on a layer, `levels` to cut it at a level, `mask` `from: "lightness"` on the coat, and again with the same `seed` cut higher for the next coat in.

**Soft shapes.** `draw_shape` with `smooth: true` is anti-aliased and takes fractions, so there is no need to draw large and shrink: `width: 0.6` is a fine faint line, a `curve` with `end_width: 0.3` ends in a point. `apply_filter` `gaussian_blur` on their layer softens them further. Leave `smooth` off for pixel art.

**An outline.** `apply_filter` `pixel_outline`: one hard pixel round what the layer shows. `selective: true` makes each of its pixels a darker shade of what it borders, softer than one dark line. `inside: true` recolors the outermost pixels, when there is no room outside. The filter called `outline` is a soft one, for painted art.

**A palette swap** (a red knight made blue). `set_palette` with `set: {"b": "#3b5dc9"}` and `recolor: true` changes every pixel of that color on every layer and frame. For one layer: `apply_filter` `replace_color`.

**A ramp.** `set_palette` with `ramp: ["#3a1f2b", "#ffcd75", 5]` adds even steps. Shift the hue a little along it (shadows toward blue or purple, lights toward yellow): it looks better than one color made darker.

**A seamless tile.** Draw it, `apply_filter` `offset` with `dx` and `dy` half its size (it wraps round), mend the seam now in the middle, and look with `render` `tiled: true`. Or have it done: `apply_filter` `mend_seam` fades each side into the other's mirror image, `direction` `across`, `down` or `both`, `width` pixels in; select a panel first to make its own two sides meet. Filters read the canvas's edge pixels on past the edge, so a blur, sharpen, median or emboss puts a seam back into a tiling picture: give them `wrap: true`, and they see the opposite side there instead. With a selection, `wrap` still changes only the selected pixels and mixes in what is round them, across the edge too.

**A tileset.** Draw the tiles on a grid (`render` with `grid: 16`), then `export` with `kind: "tileset"` and `cell: [16, 16]`: repeats, flipped ones too, are left out, and the `.csv` and `.json` say which tile goes where.

**Repeated parts.** Draw one window, leaf or leg, then `stamp` it: `at` takes a list of places, `flip` makes the other hand, `swap` other colors.

**A mask.** Hide without erasing. `mask` `add` makes one: from the selection, `show_all`, `hide_all`, or another layer's `lightness` (`add_layer` noise, filter it, `mask` `add` with `source` naming it, then hide it). `mask` `paint` draws on it with the drawing tools, in grays: `{"action": "paint", "layer": "rust", "calls": [{"tool": "fill", "arguments": {"gradient": {"from": [0, 0], "to": [0, 63], "colors": ["white", "black"]}}}]}`. `show` looks at it. Black hides. A layer `clipped` to a masked one still shows where the mask hides: give it a mask too.

**An adjustment layer** recolors what is below it and can still be changed: `add_layer` with `adjustment: {"filter": "hue_saturation", "settings": {"hue": 40}}`, later `set_layer` with `adjustment: {"settings": {"saturation": -30}}`. The filters: brightness_contrast, levels, curves, color_balance, hue_saturation, posterize, gradient_map, black_white. `clipped: true` keeps it to the one layer below; `mask` `paint` keeps it off parts; `opacity` weakens it.

**Effects** draw round and over a layer's pixels without touching them: `set_layer` with `effects: {"stroke": {"color": "#000000", "size": 2}, "drop_shadow": {"distance": 4, "size": 6}}`. Giving only `size` later keeps the rest; `false` takes one off (`effects: false`, all). They do not wrap round a seamless tile, and `inner_glow` and an inside stroke also draw along the canvas's edges.

**Ground, walls, sky.** `fill` with a `pattern`, in a selection or on an `alpha_locked` layer: `noise` for grass and stone, `bricks`, `scatter` for stars, tufts and grit, `dither` between two colors. Patterns meet at the canvas's edges when `size` divides the canvas. A sky: `fill` with a `gradient` whose `style` is `"bayer4"`, which uses only the colors given.

**Words.** `draw_text`: `medium` is 7 pixels tall, `small` 5. `outline` or `shadow` keeps it readable over a picture. Do not draw letters by hand.

**A photo made pixel art.** `open_document` it, `canvas` `scale` to 48 or 64 across with `smooth: true`, `set_palette` `from_image: 12`, `apply_filter` `palettize` with `pattern: "none"`. Then mend what matters, the eyes first.

**An animation.** Draw frame 1. `frames` `add` copies it; change what moves; add the next. `ms` sets the time (100 is usual; 60 to 80 is quick). `render` with `onion: true` shows the frames before and after behind this one, `frame: "all"` shows them side by side, and `check_art` with `frame: "all"` says when one repeats or the feet leave the ground. `frames` `tag` names a run (`walk`). `export` to `.gif` plays it; `kind: "sheet"` lays it out for a game, with a `.json`. A background that does not change: `set_layer` with `continuous: true` before adding frames, and they share its picture.

**A sprite sheet, taken apart.** `open_document` with `cell: [32, 32]` makes each cell a frame.

**Worn metal or enamel.** Paint the flat color on its own layer, then on a layer above: `scatter` with `marks: "scratches"`, `within: "below"`, `colors` of one lighter and one darker than the paint. On another, chips: `scatter` with `toward: "rim"` (or `"edges"` of a `region`), `falloff` about 12, `size: [2, 12]`, and `coats` of a light rim `{"color": "#8d8d72", "shift": [-0.7, -0.7]}`, a primer `{"color": "#4c3324"}` and bare metal `{"color": "#77736c", "scale": 0.6, "shift": [0.4, 0.4]}`. `ragged_edge` with `side: "edges"`, `depth: [0, 5]` rubs the edges bare. Grime: big blobs (`size: [10, 40]`) on a layer at `opacity` 0.4, then `gaussian_blur`.

**Torn and stitched cloth.** `ragged_edge` with `side: "bottom"`, `color: "transparent"`, `depth: [6, 24]`, `threads: 0.15`, and `tears: [[0.3, 80, 22]]` for a rip (name every layer of the cloth in `layers`). Stitches: `scatter` with `marks: "dashes"` and a `path` along the hem; `coats` of a dark one `shift: [1, 1]` and then the thread's color raise them. `angle: 90` crosses the path, as over a patch's rim.

**A texture for a model** (Resin's, say). `model` with `path` attaches the `.glb` and says what parts it has and where each lies on the texture; in a session that has made or opened no document yet, it also opens the texture inside the file (`open_texture: true` asks for that later; `open_document` opens a `.png` of your own). `render` with `uv: true`, or with part names, draws the faces' edges over the canvas: that is where paint shows on the model. Add a layer and draw on it. `select` with `what: "part"` keeps drawing, fills, gradients and filters to one part, and `by: 2` or so reaches past its edges, so the smaller mip levels pick up no seam. `render` with `view: "model"` shows the model wearing the document as it is: turn it with `yaw` and `pitch` (look from several sides), come close with `magnify`, or look at some parts with `part`. A face that is mirrored or shares its place with another shows the same paint. Then `export` to the texture's `.png` with `overwrite: true`: the `.glb` itself is not written.

**Many layers at once.** Names with a `*`: `set_layer` `layers: "shadow *"`, `opacity: 0.5`; `transform` `layers: "*"`, `frame: "all"`, `by: [0, -1]`.

**Another format.** `open_document`, then `save_document` with a `path` ending in `.ase`, `.psd` or `.qsk` and `copy: true`, or `export` for a flat one. The answer says what a format cannot hold.

## Quality

- **Few colors.** A 16 x 16 sprite needs 4 to 8. Each surface gets a base, a shadow and a light, no more.
- **One light**, from the top left as a rule. The same side of everything is lit.
- **No stray pixels.** A lone pixel of its own color reads as dirt, unless it is an eye or a glint.
- **Clean lines.** A curve's steps grow or shrink evenly: runs of 1, 2, 4 and not 1, 3, 1, 4. In a one-pixel line take out the corner pixels that make it look doubled.
- **Do not shade round the edge** in rings (pillow shading): shade by where the light falls.
- **Outline in a dark color of the palette**, not always black; where light hits, a lighter one.
- **Look at it at its own size** too (`render` `zoom: 1` or 2): that is how it will be seen.
- **Turn by quarters, scale by whole numbers.** `transform` keeps the palette at any angle, but small art turned by 10 degrees needs mending by hand.

## Files

- `save_document`: `.qsk` keeps everything. `.ase` and `.aseprite` keep layers, frames, tags and the palette; `.psd` keeps the layers. A picture that was opened is saved as a new document, never over the picture.
- `export`: `.png`, `.jpg`, `.webp`, `.bmp`, `.tga`, `.tiff`, `.gif`, `.apng`; a sheet, frames, a tileset; a palette as `.gpl`, `.hex`, `.pal`, `.act` or `.aco`. `scale` enlarges by whole pixels.
- A file this session did not open or write, or that something else has changed since, is not written over unless `overwrite` is true.
- If a person has the same `.qsk` open in the app, their window does not follow what is saved here: they open it again to see it.
- Not here: text in a computer's fonts (`draw_text` has pixel fonts), slices, tilemaps and skeletons (files that have them keep them), and drawing in the app's open window: this server's document is its own.
