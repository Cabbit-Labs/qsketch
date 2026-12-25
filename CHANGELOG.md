# Changelog

All notable changes to qSketch are documented in this file.

## Unreleased

- Nine brushes for painting worn textures: **Rust Bloom**, **Flaked Paint**, **Paint Chips**, **Grime Wash**, **Rain Streaks**, **Stone
  Grain**, **Strata**, **Stone Pits** and **Lichen**, made of five new tips (Wear and Weather) and eight new grains (Wear, and Stone & Earth).
  They join a brush list you already have. How each is used: `docs/BRUSHES.md`.
- MCP server: `stroke` takes `texture`, `texture_scale`, `texture_depth` and `texture_invert`, so any brush paints through any of the app's
  grains.

## 0.78.0 — 2026-12-25

- **Pixel Eraser** (`Shift+E`), a tool of its own beside the Eraser: hard-edged, with a square and a round tip one click apart in the options
  bar, and its own size and settings.
- The **Square** tip with anti-aliasing off is exact: an N px one marks N × N pixels and its lines step along the pixel grid, like the round
  tip's. It used to come out about a tenth smaller than its size.
- **Liquify** no longer loses its work to other edits. Changing a layer's opacity, blend mode, locks, name or place, or the selection, leaves it
  open with the warp in place; moving the opacity slider used to throw every stroke away. Any other edit applies the work first, as an undo step
  of its own, and Undo goes back into Liquify with its strokes. Undo also takes back a Reset or a Cancel, and closing the file or quitting asks first.
- Autosave covers Liquify while it is open, so a crash costs a few minutes of it at most. Saving in the middle keeps it open too, and the document
  still counts as changed after that: saving and then canceling used to leave the warp in the file with nothing to show for it.
- In Liquify, `[`, `]` and `Ctrl`+wheel size its own brush (they sized the paint brush), and **Show original** shows the picture without the
  warp for as long as it is held.
- `B` swaps between the Brush and the Pencil, and from any other tool goes back to the one of the two used last.
- The Pencil and the Pixel Eraser show the exact point the pointer is at, inside the pixels they outline.
- `Ctrl+PageDown` and `Ctrl+PageUp` step through the open tabs in the order they are shown, Home included (Window ▸ Next Tab / Previous Tab).
- The **Home** tab can be closed. With nothing open the canvas area stays and shows a star pattern in the theme's colors; Window ▸ Home brings
  the tab back.
- The prompt for unsaved changes brings up the file it asks about, names it and its folder, and keeps the picture in view. Afterward the
  document that was in front comes back.
- The Layers panel's icons stay on its bottom edge at any size. They could slide out of sight under the status bar.
- A panel layout saved while no panel had the focus is read back at the next start. It was thrown away for the default one.
- **`qsketch --mcp`**, a Model Context Protocol server: an agent such as Claude Code makes and edits pixel art, sprite sheets, tiles,
  palettes and layered files with 31 tools, and looks at what it made, without a window. It can also shade a flat shape by where the light falls, write in pixel
  fonts, fill with bricks, noise and dithers, stamp copies, and check a sprite for stray pixels and jagged lines. See "Agents (MCP)" in the README.
  - It paints with the app's brushes, draws anti-aliased shapes, and wears a surface or an edge in one call: chips, scratches, stitches, tears.
  - It adds layer masks, adjustment layers and layer effects.
  - Its filters can wrap round the canvas, and `mend_seam` makes a texture's opposite sides meet.
  - It attaches the `.glb` a texture is for, draws the faces' edges over the canvas, selects the pixels of a part, and shows the model wearing
    the picture.
- Making a picture smaller with Bilinear averages every pixel that goes into one. It looked at four of them, so a photo made much smaller came
  out rough.
- Merge Down, Merge Group, Merge Visible and Flatten Image keep every frame of an animation. They merged only the frame being shown and lost the
  other frames' pictures.
- **Back to Resin** finds Resin on Windows: `resin.exe` beside qSketch, in the folder Resin's installer recorded, or in Program Files
  (it needed Resin on the path before, which its installer does not do).

## 0.77.0 — 2026-12-11

- The Model tab is now only the 3D view. Its controls (Open, Rotate, the
  texture choice, parts, colors and sections) moved to a **Model** section at
  the bottom of the Info tab, shown while a model is open, so the view and
  the controls can be docked apart. When the Info tab is closed or behind
  another tab, an **Options…** button in the view's corner brings it forward.

## 0.76.1 — 2026-12-11

- Picking a brush preset for the Pencil or the Eraser no longer switches their
  anti-aliasing back on. A pixel pencil that takes the Flat Marker gets its
  tip and stays a pixel tool; a preset can still switch anti-aliasing off, as
  Pixel does.
- A brush with anti-aliasing off and an image tip (a pencil holding the Flat
  Marker, say) stamps the same whole-pixel shape with every dab, and its
  cursor keeps that shape as the pointer moves. It used to be stamped at the
  pointer's sub-pixel position, so the shape wobbled by a pixel here and
  there.

## 0.76.0 — 2026-12-11

- The brush cursor is one outline along the pixel grid, for every brush. A
  brush with an image tip (Chalk, Leaf, Flat Marker, one of your own) shows
  that tip's shape, turned, squashed and flipped as it will land, holes and
  all; Smudge, Blur, Clone and the selection brush outline their pixels too,
  and the outline stays up while a stroke is under way. A brush that scatters
  or jitters shows the tip it is made of, at its set size and angle.
- The cursor's outline is one thin line with no second line under it: white
  over dark paint, dark over light, pixel edge by pixel edge, so it reads on
  any picture.
- A brush that scatters also shows a dashed ring around the pointer: how far
  its dabs can land.
- A soft or anti-aliased brush is outlined where it is down to half strength,
  the edge it is seen to have, instead of every pixel it faintly reaches. The
  second, inner hardness ring is gone.
- The ink preview under the cursor is for hard-edged tips only (the Pencil, a
  brush with anti-aliasing off): pixel work, where the color is judged before
  the press. A soft brush no longer paints a blob over what it is about to
  cover.
- **UV Guides** in the Model panel draw the edges of the model's faces over
  the texture's canvas, where they lie on it. They are only shown, never saved
  into the picture, and are left off for a model of more than 20,000 triangles.
- A model exported by Resin opens with the UV guides on and a **Back to Resin**
  button: it saves the texture and brings Resin forward on the model's
  project, which takes the texture in.

## 0.75.0 — 2026-12-04

- `qsketch --tool <name> <file>` opens the file and picks that tool (by its
  name, such as `brush` or `"Clone Stamp"`), in a running window too. The
  Print key's area capture uses it to open the capture with the Brush ready.
- Double-clicking the empty part of a document tab bar opens File > New.
- The blank picture qSketch starts with takes the size of an image on the
  clipboard, as File > New already did.
- The tool options bar keeps one height whatever it shows: a paste's fields
  no longer leave it taller after the paste is done. When its controls don't
  fit across the window they wrap onto another row, and each row adds the
  same fixed height.
- Gradient: a Custom mode beside foreground → background, with up to 8 colors
  of your own, evenly spaced (+ adds one, right-click removes one, ⇄ reverses
  them). The drag line shows a dot in each color where it will land.
- The cursor shows the mark before it is made. Brush, Pencil and Line paint
  the pixels a press would mark in the foreground color, each as strongly as
  the tip lays it down (a soft tip shows its fade); Rectangle and Ellipse show
  the block a drag starts with, and fill the shape in the foreground color
  while it is dragged instead of outlining it.

## 0.74.0 — 2026-11-18

- Inputs keep their size. A number, a dropdown, a slider's value or a text
  field is as wide as its place in the layout, not as wide as what it shows,
  so nothing beside it moves as it changes: the tool options bar no longer
  shifts when the brush goes from "Size 8 px" to "Size 275 px", and a long
  name no longer widens a dropdown or a panel. Text that does not fit scrolls
  while you type it and ends in "…" when shown, the whole text on hover.
- Long layer names stop with "…" before the lock, ½ and fx toggles at the
  right of the row, instead of running under them; the Timeline cuts layer
  and tag names the same way instead of mid-letter.
- Recover Unsaved Work: a long file path no longer runs under the Recover and
  Discard buttons and hides how old the snapshot is.
- Renaming a layer ends again with Enter or a click elsewhere; the name field
  used to keep the keyboard, so the rename never finished.
- Escape closes Preferences, as it does the other dialogs (not while a
  shortcut or mouse chord is being recorded, or while typing in a field).
- Internals: the theme, icons and the Model panel's 3D view moved into shared
  crates so Resin, qSketch's 3D sibling, uses the same code; nothing changes
  in use.

## 0.73.0 — 2026-11-17

- Closing a picture that had been changed and then undone back to its saved
  state no longer leaves a recovery snapshot behind. The next launch used to
  offer it under "Recover Unsaved Work" although nothing was lost.

- Selection tools: with a selection already there, `Ctrl+Shift` intersects
  and `Ctrl+Alt` subtracts, beside `Shift+Alt` and `Alt`. `Shift` still adds.
- The rectangle and ellipse marquees keep to a square or circle only while
  `Shift` is held alone with nothing selected. `Shift` with `Ctrl` or `Alt`
  picks how the new selection combines and no longer squares it.

- Model panel: a model made of named parts (glTF nodes) lists them. Parts
  that share a slot (`extras.slot`), such as a character's helmets or the
  weapons on one arm, get one choice per slot, so you see one at a time;
  other parts get a checkbox. Parts the file marks hidden
  (`KHR_node_visibility`) start hidden. A hidden part is not drawn, cannot be
  clicked, and claims no texels on the canvas.
- Such a model starts with its parts as its sections, instead of the
  automatic sectioner, so Select on Canvas limits painting to a named part.
- Dim Unused Texels darkens the texture wherever no shown part reads it, so
  you can see which pixels painting would change on the model as it is shown.
- Which parts are shown is kept beside the model and comes back when it is
  opened again. The parts list folds away under its own header, the section
  list leaves out hidden parts, and a model opens framed on the parts shown.
- A model that carries its own texture opens wearing it: the image an
  earlier Extract Texture saved beside it, with your paint, or the texture
  inside the file, extracted then. It used to wear whatever document
  happened to be active.
- Palette regions, for console textures: a model whose texture says which
  rectangle may use which colors (`extras.palette_regions` on its glTF
  image, as a PlayStation texture page and its 16-color table) keeps every
  stroke there to that region's colors, soft edges made solid or
  see-through, while Keep to Texture Palettes is on. The Model panel shows
  the colors of the region under the pointer to pick from, and says when
  the brush color is not one of them; the brush color always comes from
  the regions' colors.
- In a wide, short Model panel (a window tiled to half a screen) the
  controls sit in a scrolling column beside the 3D view instead of leaving
  it a strip.
- The Model panel opens docked beside the canvas instead of floating over it,
  so the paint and the model can be watched together. Long part and section
  names are cut at the panel's edge instead of widening it past its border.

- Model panel: a model whose glTF asks for crisp texels (its texture sampler's
  `NEAREST` filter) is drawn without smoothing, and one whose material uses
  `alphaMode: MASK` leaves out its see-through texels instead of showing them
  gray. Console and pixel-art models, such as a PlayStation character exported
  with its texture pages, now look on the model as they do on the canvas.

- Paint on a locked palette or in a palette region now shows its final colors
  while the stroke is still going, so a soft brush's in-between colors no longer
  appear and then jump at the end of the stroke. Only the display snaps early:
  the stroke blends exactly as before.

- Model panel: its 3D view never asks the GPU for a picture bigger than the
  screen or the GPU's texture limit. A newly docked panel could be laid out
  far past the screen for its first frame, which took a large allocation and,
  where the GPU's limit is low (software Vulkan), stopped qSketch.

- Model panel: which parts are shown is also kept by name, so a model exported
  again with more parts (a new variant, say) opens with the choices it can
  still name, instead of starting over. A slot whose chosen part is gone shows
  the one the file shows.

- A window left full screen (F11) opens full screen again, on the same
  monitor. Only a maximized window used to be remembered, so full screen came
  back as the last windowed size.
- A window left maximized opens maximized again on Linux (X11). The window
  manager could ignore the request made while the window was being created,
  so it came back at its last windowed size, and closing it then forgot that
  it had been maximized.

## 0.72.2 — 2026-11-16

- Model panel: right-click a section to rename it or merge it into another.
  The sections are saved in `name.sections.json` beside the model, along with
  which way up you turned it, and come back when the model is opened again.
- Models you open are listed in File ▸ Open Recent, and the empty Model panel
  has a button to reopen the last one.
- Ctrl+Alt+right-click on the canvas selects the model section painted at
  that spot, so you can ask "which part is this?" from the texture side.
- Models open in the background with a spinner, and sections are found for
  models of any size (over 400,000 triangles used to wait for a button). The
  canvas highlight of a section is drawn as one image, which on a
  million-triangle model cuts the cost of having a section selected from 40%
  of a processor core to nothing measurable.

## 0.72.1 — 2026-11-16

- Model panel (Window ▸ Model), from testing it by hand on generated and
  hand-made models:
  - Extract Texture saves the texture stored inside a `.glb` as an image
    beside the model and opens it to paint on, so a model no longer needs its
    texture as a separate file first.
  - Middle or right-drag slides the model, so you can zoom in on a part that
    is not at its center. Reset View puts it back.
  - Select on Canvas clears the section's tint, which used to cover what you
    painted on both the canvas and the model. The selection outline marks
    the section from then on.
  - The panel opens larger, and a long list of sections scrolls instead of
    squeezing the 3D view.
  - Rearrange Texture is disabled with a reason while there is no texture to
    rearrange (it used to do nothing when clicked).
  - A model that fails to open names the file and the cause, and a Draco or
    meshopt compressed model says that compression is the problem.

## 0.72.0 — 2026-11-16

- File dialogs (Open, Save As, every export and import) belong to the app's
  window now: they stay on top of it instead of getting lost behind it, and
  clicking the app while one is open no longer brings up the desktop's
  "qsketch is not responding: wait or force quit?" prompt (X11).
- Rig usability, from rigging and animating a walking cat in the app (legs on
  IK, a mesh tail, a blink, two skins, two animations):
  - The Rig panel's controls keep their place. Layer, Mesh and Limb each
    start at a fixed spot (they used to share one row and slide sideways with
    the selection, so Attach could end up where Make mesh had been), the row
    names line up in a column, and the Bone tool notice sits at the end of a
    row instead of pushing everything down.
  - Show and Hide switch a layer at once, whatever the easing for new keys
    is, and a layer's first opacity key also keys how it was at the start, so
    a blink keyed at 0.9 s no longer hides the eye from 0 s. To fade, set an
    opacity and Key it.
  - The layer finder (Ctrl+Shift+right-click) picks from what the canvas
    shows with the Bone tool: parts where the pose puts them, and not layers
    that the worn skin or an opacity key hides.
  - Import Images as Layers replaces the untouched blank document the app
    starts with, so the parts set the canvas size instead of landing in a
    corner of a 1920×1080 canvas.
  - A bone grown from another continues its name (tail, tail 2, tail 3)
    instead of "bone 7".
  - Auto weights uses the whole chain of bones under the layer's bone, so a
    three-bone tail bends along its length.
  - A document that was fitted to the canvas stays fitted when a panel is
    resized, in both directions.
  - Smaller things: a new child bone's angle reads 0° instead of 360°; the
    curve graph's legend gives each line its own range and starts on a
    timeline that moves; the bone name field is wider; Attach says when it
    will move a layer from another bone.
- Rig: **mixing** (crossfades). With more than one animation, the Rig panel
  has a "mix" time: pick another animation while one plays and the pose blends
  into it over that long, the way a game switches animations, with a note
  showing how far the mix is. The animation being left keeps playing during
  the blend. The mix time is exported (`mix` in `docs/RIG_FORMAT.md`, with the
  blending recipe), the reference runtime gets `poseMix` and `partAlphaMix`,
  and the reference player crossfades when you switch animations.
- Rig: **skins** (Rig panel > Skin), to swap outfits or whole characters on
  one skeleton. A skin is a named set of layers: tick "Active layer in this
  skin" to put a layer in the skin being worn. A layer in a skin shows only
  while that skin is worn; layers in no skin always show; "All layers" wears
  none, to work on the art. Duplicate copies a skin to swap a few layers out.
  Every animation plays in every skin, and the worn skin is what Bake and
  Export Animation draw. The game export writes the parts of every skin with
  the skins they belong to (`skins` in `docs/RIG_FORMAT.md`), and the
  reference player has a skin picker.
- Rig panel: when the Bone tool is not the active tool, a line says the canvas
  shows the layers as drawn, with a button to switch to it.
- Rig: a **curve graph** (Rig panel > Curves). It plots the selected bone's
  turn, move and scale over time, plus its IK mix and the active layer's
  opacity, on the same time axis as the dopesheet. Each stretch between two
  keys has two handles: drag them to shape how the value gets from one key to
  the next, past the keys if you like (overshoot, anticipation). A row of
  presets (Linear, Stepped, Ease in-out, Ease in, Ease out, Overshoot,
  Anticipate) and four number fields set the same thing, so the easing of a
  key can now be changed after it is set; Apply to all gives every key shown
  the same easing. Click a curve to pick another stretch, a name on the left
  to hide its curve, anywhere else to scrub. Overshoot and Anticipate are also
  in "Easing for new keys".
- Rig, from animating a 15-bone clockwork machine in the app:
  - Gears: a bone can be **turned by** another bone (Rig panel > Bone > Turned
    by) with a ratio, so you key one gear and everything meshed with it
    follows, through whole gear trains. The ratio starts as the ratio of the
    two bones' lengths (draw each bone from hub to rim), negative for meshed
    gears. Drives are part of the live pose, Bake and the game export
    (`drives` in `docs/RIG_FORMAT.md`, and the reference runtime).
  - Full turns: the Bone row shows the selected bone's turn, move and scale at
    the playhead as numbers you can type or drag. The turn is not limited to
    half a turn (720 is two spins), and −360° / +360° buttons add a full turn,
    so a wheel that spins needs two keys instead of four per turn.
  - The key track is now a dopesheet: one row for every bone, IK constraint
    and layer opacity the animation keys, names on the left. Click a row to
    select its bone or layer; drag and right-click keys in any row. It sits at
    the bottom of the panel, so the controls above no longer move as rows
    appear.
  - Bone row: rename the selected bone, change what it hangs from (the bone
    stays where it is), pick any bone by name from a tree (for bones that lie
    under other bones), and Key holds the bone's pose at the playhead.
  - Copy pose / Paste pose repeat a bone's pose at another time or on another
    bone (a pendulum's swing, four times over).
  - New bones take the active layer: a bone you draw is attached to the active
    layer and named after it when that layer follows no bone yet. With the
    layer finder (Ctrl+Shift+right-click) rigging a part is two gestures.
  - Ctrl+drag with the Bone tool starts a root bone again (the quick-move
    shortcut had taken it over), also on top of another bone, so two clock
    hands can share an axle.
  - A playhead parked on the very end of a looping animation edits the end
    keys instead of showing the start.
  - Export Animation starts on the animation picked in the Rig panel.
- File ▸ Import ▸ Import Images as Layers…: each picked image becomes a layer
  named after its file, in file-name order (a new document when none is open).
- The canvas fits the document again when a panel opening under it (or a
  smaller window) would cut off a document that showed whole.
- Fixed: typing a code into the Color panel's Hex field did nothing (each
  keystroke was thrown away).

## 0.71.0 — 2026-11-15

- Guides: drag from the ruler corner for a 45 degree guide, Shift-drag turns any
  guide (Shift+Alt for free angles), snapping works on diagonals and their
  crossings, and View > Rulers & Guides > Add Center Guides (or double-click the
  ruler corner) adds the middle ones.
- Straight lines: Shift+click starts from the end of the last committed stroke,
  and right-click cancels a stroke or shape you are holding.
- Re-transforming pixels you just transformed resumes from the original pixels
  so nothing softens (a Preferences toggle).
- Brightness/Contrast, Hue/Saturation and Color Balance open at zero.
- New Blur brush tool, and a Soft edges option for the Magic Wand (on by
  default) so moved selections leave no faint outline.
- Sliders: double-click a percent slider to reset it, right-click a value for
  quick values. Layers: a layer finder (Ctrl+Shift+right-click on the canvas),
  an outline of the hovered layer, a half-opacity toggle on each row, colored
  H/S/V bars, and Ctrl+Q no longer quits twice when rebound.
- Skeletal animation: a bone rig saved with the document. File ▸ Rig Animation…
  edits bones, attaches layers to bones, keys move / rotate / scale with
  easing, previews the pose live, and bakes an animation to ordinary frames
  (GIF, sprite sheet, PNG sequence).
- New Bone tool (Shift+B): drag on the canvas to add bones, drag a tip to turn
  or resize one, a head to move it. With an animation selected the same drags
  key the pose at the current time and the canvas shows the layers posed.
- File ▸ Export Rig for Games…: writes `rig.json` (bones, parts, animations with
  easing) and a PNG per layer, in the format described in `docs/RIG_FORMAT.md`.
- Two-bone IK: select a bone with the Bone tool and press Add IK to make it and
  its parent a limb that reaches for a new target bone. Move the target and the
  limb follows; edit the mix, flip the bend, and key both over time. IK is part
  of the live pose, baking and the game export (see `docs/RIG_FORMAT.md`).
- Mesh weights: with the Bone tool, Make mesh lays a grid over the active layer
  and weights every vertex to up to four bones, so the art bends at joints
  instead of folding. Auto weights from nearby bones (or all bones), then paint
  the weights on the art with a brush (Alt removes). Meshes show in the live
  pose, in Bake, and in the game export and reference player (see
  `docs/RIG_FORMAT.md`).
- Bone tool polish, from using it in the app: Shift+drag grows a child bone from
  the selected bone's tip (and a bone started near that tip snaps onto it);
  moving a bone by its body follows the pointer instead of jumping; a new mesh
  starts rigid and only blends once you ask for auto weights or paint; there is
  a Play/Pause button for the animation preview; the options bar keeps rarely
  used and destructive actions (animation settings, flip bend, remove IK,
  auto weights, remove mesh) in small menus so it fits and nothing destructive
  sits next to a common button; bone outlines no longer spike at the tip.
- The Bone tool's controls moved out of the crowded options bar into a Rig
  panel under the canvas (it opens with the tool and shares tabs with the
  Timeline; Window > Rig): the animation, a play button and a key track you can
  click or drag to scrub (right-click a key to delete it), easing for new keys,
  and sections for IK, the active layer's mesh and weights, and what the layer
  follows, plus Export for games and Bake. The options bar is now just a status
  line and hint.
- Rig panel, from more testing: drag a key on the track to retime it (5 ms steps,
  replaces a key it lands on; undoable); while painting weights, pressing on a
  bone now selects it only on a plain click, and a drag paints, so you can paint
  across the bones that lie over the art; the transport row wraps in a narrow
  panel.
- The Rig panel is more compact: Limb, Mesh and Layer share one wrapped row
  instead of three stacked columns, and the panel opens at about 28% of the
  window instead of 42%, so the canvas keeps its room.
- Rig panel, from animating a 20-bone dragon in the app: Close loop (copies each
  timeline's first key to the end so a loop is seamless), Key all (holds every
  animated bone's pose at the playhead), and Ctrl+drag on a bone's tip in an
  animation to scale it (a flame growing out of a mouth). Ctrl also works
  wherever the Bone tool used Alt (new root bone, removing weight), since many
  window managers take Alt+drag.
- Show, hide and fade layers in an animation: each layer can be hidden at rest
  (Rig panel > Visibility > at rest) and keyed on an "opacity" row of the key
  track (Show, Hide, or a typed opacity; stepped easing switches instantly,
  linear fades). A flame can now appear only while a dragon breathes fire. It
  works in the live preview, Bake (as cel opacity) and the game export, whose
  `parts` timelines and part `alpha` are in `docs/RIG_FORMAT.md` and the
  reference player. Scrubbing the Rig track now snaps to 5 ms steps, so keys
  land on round times.
- Frame animation and the rig now play nicely together. Bake uses each frame's
  own art: a document with several frames plays them alongside the rig (the
  baked frame at time t shows the document frame showing at t, wrapping for a
  loop), instead of repeating only the current frame's drawing. Export Animation
  (GIF, sheet, PNG sequence, video) has a Rig option that bakes an animation
  first, so the export is posed. The live pose preview follows the Timeline's
  current frame and no longer draws onion skins over a posed picture. Meshes
  cover a layer's art in every frame.
- Frames and the rig scrub together: with the Bone tool and an animation
  selected, a document with several frames gets a frames band on the Rig track
  (the frames cycle across the animation, the one in use highlighted) and a
  Sync frames toggle. Scrubbing or playing the rig steps the frames; picking a
  frame in the Timeline moves the rig playhead to that frame in the cycle it
  is in. Baked frames always cycle, even under an animation that plays once,
  so a short hand-drawn flicker lasts a whole fire breath.
- Export for games carries frame art: a part whose picture differs between the
  document's frames is written as one image per distinct picture, with a
  per-frame `images` list and the frame lengths in `frames` (see "Frame art" in
  `docs/RIG_FORMAT.md`). The reference runtime (`QRig.frameAt`, `partImage`)
  and player swap the pictures as the frames cycle. Parts that never change
  still get one image.
- Keying a bone's position or rotation for the first time at a later time also
  keys its rest value at 0, so animations start from the setup pose instead of
  already being posed at the first frame.
- A reference rig player in `examples/rig-player/`: a browser page that plays
  exported rigs, a dependency-free JavaScript runtime to port to other engines,
  and a test that checks it against the editor's own poses.

## 0.70.0 — 2026-11-10

- Slimmer, denser interface for high-DPI displays: a smaller, more even text
  scale (11.5 pt body, 9.5 pt small), tighter spacing and widget heights,
  slimmer dock tab bars and dividers, and thinner panel margins.
- The Tools strip is now at most two columns wide and pinned to just what two
  columns need, so the canvas gets the space; its separators are thinner.
- Layer rows are shorter (32 pt rows, 40x30 thumbnails), so more layers fit in
  the panel.
- The status bar hint no longer draws over the layer name on narrow windows; it
  is shortened with an ellipsis instead.

## 0.69.0 — 2026-11-08

- New Model panel (Window > Model): open a `.glb` and see the document on it as
  a live texture while you paint. `docs/Q3D.md` has the plan for what follows.
- The Model panel finds a model's parts automatically. Select one by name or by
  clicking the model to highlight it there and on the canvas.
- Rearrange Texture in the Model panel lays a model's texture out again with each
  part in one continuous island, removes surfaces nothing can see, and writes a
  new model and texture beside it.
- Select on Canvas in the Model panel turns a section into the selection, so
  painting stays inside that part of the model.
- Linux: window snapping works on high-DPI displays. The minimum window size
  is now 480x320 points; at 2.4x scaling the old 900x560 was larger than half
  of a 4K monitor, so the window manager refused to tile the window.
- Linux/X11: no more stutter from vsynced presents, which stalled for about
  100 ms at a time. X11 now presents without vsync, capped at about 120 fps
  (set `QSKETCH_VSYNC=1` for the old behavior). `QSKETCH_FRAME_STATS=1` logs
  frame pacing.

## 0.68.0 — 2026-10-30

- File ▸ Open Recent ▸ Open All Recent (also "Open last session" on the Home
  tab) reopens every tab that was open when qsketch last ran, which is
  handy after a restart or a crash. The list is kept up to date as tabs come
  and go, and quitting normally does not clear it.
- Undo (Ctrl+Z) in Liquify takes back the last stroke instead of ending the
  whole liquify session. Redo (Ctrl+Shift+Z / Ctrl+Y) puts a stroke back;
  Reset still undoes everything and Cancel leaves the picture untouched.
- Closing a tab now moves to the neighboring document instead of the Home
  tab. Home is only shown when no other document is left to show.
- Cancel in the "Save changes before closing?" prompt now actually cancels.
  It used to bring the same prompt straight back, so "Don't Save" was the
  only way out; Close Others and quitting stop at the first Cancel too.

## 0.67.0 — 2026-10-14

- The rotation anchor can be moved, like Photoshop's reference point. In
  Free Transform (Freeform and Rotate modes, and a lifted selection's box)
  the crosshair at the center is now a handle: drag it anywhere, even
  outside the box, and rotating turns the pixels about that point. It snaps
  to the center, corners and edge midpoints (hold Alt to place it freely),
  rides along when the box is moved, and the X / Y fields and the angle
  field in the options bar now refer to it.
- The default brush edge is softer, and the softness is adjustable. A new
  "Edge softness" slider (Brush Settings, under Hardness, and in the tool
  options' More menu) sets the width of the feathered rim from 1 px (the
  old crisp edge) to 16 px; the default is 2.5 px. Brushes you saved keep
  their old crisp rim, and an untouched default brush moves to the new
  one. Pencil, Ink Pen, Pixel and the selection brush stay crisp, and
  nothing changes with Anti-aliasing off.
- 42 new round, soft brush tips (52 in all): soft rounds from 0% to 90%
  hardness, falloff curves (linear, quadratic, cosine, Gaussian, airbrush
  tail, glow, dome), rings and halos, and natural rounds (charcoal, pastel,
  chalk, sand, spray, stipple, watercolor bleed, dry brush, sponge, torn
  edge, splatter, ink blot). The tip and texture pickers are grouped under
  headings, small dabs stay smooth instead of shimmering, and imported
  tips no longer wrap at the edge.
- 56 new grain textures (64 in all), all seamless: paper, fabric, wet and
  dry media, brush marks, halftone, lines, stone and surfaces. Diagonal
  Lines and Crosshatch, which left half the tile bare, are fixed.
- Brush tips with unintended hard edges are fixed: Charcoal (cut flat top
  and bottom), Splotch (clipped by its tile), Leaf (touched the border),
  Flat Marker (aliased rim), Scratchy (hard line ends) and Chalk. A test
  now fails for any built-in tip whose edge is hard unless it is meant to
  be (Square, Hard Round AA and a few grainy ones).
- Smart pressure taper for pen strokes. Pressure that falls suddenly (a pen
  flicked off the tablet, a sensor dip) used to take the stroke from a
  medium width straight to a hair-thin needle, which looked wrong. Now the
  curved pressure can only change so fast along the stroke, so a sudden
  drop eases out into a gradual taper. Rises are allowed twice as fast so a
  stroke can still swell quickly, and deliberate, gradual pressure
  changes, mouse strokes and straight lines are untouched. The stroke
  always stops exactly where you stopped: the taper only reshapes the part
  you drew and never extends past it. Brush Settings ▸ Shape Dynamics ▸
  Pressure Taper sets how long the tapers are (40% by default; 0% gives the
  raw pressure back).
- The zone that rotates a transform box now hugs its outline. It used to be
  a 20 px margin around the box's bounding rectangle, which for a turned
  box reached far into empty corners, so a press that was merely near the
  edge could spin the pixels when the aim was to move them. It is now a
  10 px strip measured from the outline itself. A press beyond it no longer
  rotates anything: it lets go of the box and goes to the active tool (the
  cursor there was already the tool's own, not the rotate glyph).
- Moving a selection keeps it visible. The marching ants stay up and follow
  the pixels while the box is dragged, scaled or turned, and the Select menu
  (Deselect, Modify ▸ Feather / Expand / Contract / Border / Smooth ...)
  stays enabled: choosing one settles the move first and then works on the
  selection where you left it, instead of the menu being greyed out until
  the move was confirmed.
- Moving a selection never softens its pixels. A box that is only moved
  (same size, not turned) now always lands on whole pixels, even when a
  fractional position sneaks in, and scaling or turning a box previews with
  the same smooth filter as the final result instead of jagged
  nearest-neighbor pixels until you let go (only very large areas and
  RotSprite still use the cheap preview mid-drag).
- Every tool outlines the canvas pixel under the pointer, the one a click
  would act on, so Fill, Eyedropper, Magic Wand, the selection tools, shapes
  and brushes can be aimed exactly. The pencil and eraser keep their full
  footprint outline. Preferences ▸ Canvas ▸ Pixel cursor turns it off.
- Ctrl+Shift+T (File ▸ Reopen Closed) reopens the last thing you closed: a
  document comes back exactly as it was, unsaved edits and undo history
  included (the last five are kept), and a closed panel such as Layers or
  History returns to the dock.
- The Feather / Expand / Contract / Border / Smooth Selection dialog no
  longer stretches from the top of the window to the bottom of the screen;
  it is only as tall as its controls.

## 0.66.1 — 2026-10-04

- The rotate cursor no longer pops up near the edge of a plain selection
  (it showed with every tool, even the brush, where a press just paints).
  It now appears only once a selection is being transformed: lift it by
  dragging inside or a handle (or Ctrl+T), then the band just outside the
  live box rotates as before.

## 0.66.0 — 2026-10-03

- Trace to Vector (Image menu, also Layer › Smart Object). Turns the
  active layer into smooth vector shapes, the "posterize, then trace" route
  to edges that stay clean at any size. A floating panel previews the trace
  live on the canvas (traced in the background, so big images don't freeze
  the app): color or black & white, color detail and layer merging,
  smooth curves (with a corner angle), polygons or exact pixel edges,
  smoothness, and a speck filter, plus Logo, Black & white, Pixel art and
  Detailed presets. OK replaces the layer or adds a new one above. The
  result is a vector smart object: Ctrl+T, Image Size, canvas flips and
  turns redraw it crisp from the vector outlines at any size (scale a
  traced logo up 8× and the edges stay smooth). .qsk files keep the vector.
- Export as SVG (File menu, and from the trace panel). Writes every
  visible vector layer as real SVG paths, curves exact for moved, scaled
  or turned layers.
- Japanese, Chinese and Korean text (such as SAI 2 layer names) now shows
  in the interface, using a system CJK font, instead of empty boxes.

## 0.65.0 — 2026-10-03

- Smart objects. Layer › Smart Object › Convert to Smart Object turns a
  layer (pixels, shape or text) into a smart object that keeps its
  original pixels. Ctrl+T reopens its transform box exactly where it was
  left: scale, rotate, distort or warp it as often as you like, shrink it
  and grow it back, and it is always drawn fresh from the original, so the
  pixels never wear down. Edit › Paste as Smart Object (Ctrl+Alt+V) places
  a picture as a smart object at its full size, however small it is shown.
  Moving, Canvas Size, Crop, Image Size, and canvas or layer flips and
  turns all keep smart objects smart. Smart layers show a badge in the
  Layers panel; painting on one says how to rasterize it first (Layer ›
  Smart Object › Rasterize Smart Object). `.qsk` files keep the originals;
  PSD and Aseprite files get the drawn pixels, with a note when saving.

## 0.64.0 — 2026-10-03

- Workspace layouts for people coming from other programs. Preferences ›
  Interface and Window › Workspace offer four arrangements, applied at
  once: qsketch (the usual one); SAI 2 (two columns on the left like
  PaintTool SAI: navigator over layers, then color over tools and brush
  settings, canvas filling the rest); Photoshop (tools strip on the left,
  history and info beside a right-hand column of color, navigator and brushes,
  and a tall layers panel); and Aseprite (palette and color down the left,
  tools on the right edge, timeline and layers under the canvas). Reset
  Workspace returns to the chosen layout. The Tools panel fills a wider
  column with a grid instead of staying two buttons wide.
- Image › Crop to Selection works on a paste or transform box: all of the
  box is placed (nothing clipped by the current canvas) and the canvas
  becomes exactly the box. Drop a big picture onto a small canvas, press
  Crop to Selection, and the canvas fits it. Other layers' content outside
  the new canvas is kept off it rather than deleted.

## 0.63.0 — 2026-10-03

- Open PaintTool SAI 2 files (`.sai2`). Every layer comes in with its
  pixels, name, opacity, blend mode and visibility, stacked as in SAI 2,
  and parts that reach past the canvas edge are kept. A canvas with
  opaque paper gets a locked white Paper layer at the bottom so it looks
  the same. Folders are left out (their layers open on their own), and
  text, shape and linework layers open as plain pixels. If a file's layers
  can't be read, it opens as its merged image with a note. Open from
  File › Open, drag and drop, or the recent files list. qsketch can't save
  `.sai2`; Save goes to a new `.qsk`, and `.psd` takes the layers back into
  SAI 2.

## 0.62.2 — 2026-10-03

- Merge Down now looks the same before and after. It used to paint the
  upper layer's raw pixels onto the one below, ignoring clipping (a color
  layer clipped to line art flooded the whole layer with its color), the
  lower layer's opacity, and layer effects. The pair is now rendered the
  way the canvas shows it, then baked into one layer: clipping, masks,
  opacity, blend modes and effects all carry over. When the lower layer is
  Normal, the result is Normal at 100% with its old opacity baked in.
  Another blend mode below is kept with its opacity (the closest one
  layer can get to two).
- Merge Down, Merge Group and Merge Visible keep pixels outside the canvas
  instead of cropping them. Flatten Image still crops to the canvas.

## 0.62.1 — 2026-10-03

- Photoshop and Aseprite files keep pixels outside the canvas too. Both
  formats can store a layer (or cel) that reaches past the canvas edge, so
  qsketch now writes each layer's full extent and reads it back instead of
  cropping, PSD layer masks included. Opening a PSD whose layers reach off
  the canvas keeps that part as well. Only flat image exports (PNG, JPEG
  and the rest) are limited to the canvas, since they are a picture of it,
  and Save As no longer warns about off-canvas pixels.

## 0.62.0 — 2026-10-03

- Move groups and several layers at once. Ctrl+drag on the canvas (with any
  tool) or the Move tool now moves every layer selected in the Layers panel
  together, and a selected group moves everything inside it, hidden layers
  included. Masks, shape layers and text layers come along (a text layer
  keeps its position for later edits). Locked layers, layers in a locked
  group, and tilemaps stay put, and a note says so. With a pixel selection,
  the selected pixels move on each selected layer. Arrow-key nudges work
  the same way. One drag is one undo step.
- Layers keep pixels outside the canvas. Dragging a layer partly off the
  edge no longer crops it: what went over is kept and comes back when you
  drag it back in. That includes layer masks. Canvas Size keeps what falls
  outside the new canvas instead of cutting it, and flipping or rotating
  the canvas carries off-canvas pixels along. Selected pixels moved past
  the edge are kept the same way. .qsk files
  store it; saving as PSD, Aseprite or an image keeps only the canvas, and
  Save As warns when that would drop anything. Crop still cuts away what is
  outside the new canvas.

## 0.61.3 — 2026-10-03

- Transform and Warp handles work with the Zoom, Hand and Rotate View
  tools picked. Before, those tools passed every click through to the view,
  so warp points and box handles could not be hovered or dragged. Now a
  press on a handle or warp point drags it, and anywhere else still zooms,
  pans or rotates. Holding Space or the middle button still always
  navigates.

## 0.61.2 — 2026-10-03

- Lock Symmetry Guides (Alt+L, the lock button in the brush options, or
  View › Symmetry › Lock Guides). While locked, clicks on the axis lines
  and the center handle paint like anywhere else, so you can work on the
  pixels the axes run through without nudging them. The setting is
  remembered between sessions.
- The symmetry guide hints (drag tips, angle and center readouts) now sit
  on a dark backing beside the pointer, so they stay readable over white
  artwork and no longer run off the edge of the canvas.

## 0.61.1 — 2026-10-01

- Warp transform reworked. The lattice is now a smooth bicubic spline
  surface instead of independent projective cells, so bending one node
  eases into its neighbors: no more kinked or broken strokes where cells
  met, even on a 3×3 grid. The on-canvas grid draws the same curves the
  pixels follow. Resampling changed too: Smooth takes one filtered sample
  per pixel (no extra blur inside the picture) and anti-aliases the outline
  with 4×4 coverage, while Pixel takes one unfiltered sample per pixel for
  whole-pixel edges, so the two modes now look clearly different.

## 0.61.0 — 2026-10-01

- Editable text layers. The Text tool now starts a text layer (named after
  its first line) instead of stamping pixels onto the active layer; after
  Apply the layer stays editable. Click a text layer with the Text tool, or
  use Layer › Text › Edit Text, to reopen it with its words, font, size,
  style, alignment, spacing and color; changing the foreground color while
  editing recolors the text; drag the preview to move it. Layer › Text ›
  Rasterize Text Layer (or the Rasterize button in the tool options) turns
  it into plain pixels, as do whole-canvas operations that pixels can't
  follow. Painting on a text layer explains how to edit or rasterize it;
  the Layers panel marks text layers with a T badge. Saved in .qsk; other
  formats save the pixels and warn about the editable text.
- The Text tool's Size, Line and Track values (and the radial symmetry
  count) respond to the mouse wheel while hovered.
- Symmetry guides are live handles: drag the center to move the whole set,
  drag a mirror line to slide it across the canvas, drag a radial line (or
  Alt+drag any line) to rotate the axes, with Shift snapping to 15°. The
  guide under the pointer lights up, and Reset Symmetry Center also resets
  the rotation. Mirroring now works about rotated axes.
- Shift+B with a selection tool active opens Border Selection instead of
  switching to the Brush.
- The selection modifier dialogs (Feather, Expand, Contract, Border,
  Smooth) no longer dim the app: they float at the side and the canvas
  previews the modified marching ants live while the amount changes (the
  wheel nudges it); Cancel or Esc puts the selection back.

## 0.60.0 — 2026-10-01

- Shape layers: pixel-art vector shapes. The new Shape tool (P) starts a
  shape layer with its first click; every further click adds a point (on
  an edge it splits that edge), dragging a point moves it, Alt+click or
  Delete removes it, and the layer's pixels are redrawn from the points
  every time, with no anti-aliasing: an even-odd fill through pixel
  centers whose boundary follows the pixel-stepped edges, plus an optional
  outline of any width. Fill and outline colors, outline width and
  open/closed are in the options bar; Layer › Shape › Rasterize Shape
  Layer turns one into plain pixels (whole-canvas resizes, crops, flips and
  rotations do that on their own). Shapes are saved in `.qsk` and go to
  Aseprite and Photoshop files as pixels.
- HD index painting (Dan Fessler's method). Posterize, Gradient Map and
  Black & White are new adjustments, both destructive (Image ›
  Adjustments) and as adjustment layers (Layer › New Adjustment Layer).
  Layer › HD Index Painting › Setup builds the whole stack over the active
  layer in one go: a Bayer dither pattern layer at 25%, then Black &
  White, Posterize (one level per color) and a Gradient Map seeded from the
  document palette (or an 8-step ramp between the background and
  foreground colors). Paint in grayscale with any brush, soft or hard,
  smudge, gradients, opacity, and the layers above turn it into dithered
  indexed pixel art that re-indexes itself when you change the ramp, the
  level count or a Curves layer in between. New Dither Pattern Layer adds
  the pattern layer alone. The eyedropper's new "Current & below" sample
  mode picks the gray under the adjustment stack, so picking from the
  canvas keeps you painting in values.
- Layer › Outline… (Ctrl+Shift+O) opens the layer style on its Stroke page
  with a 1 px outline in the foreground color switched on: the
  non-destructive counterpart of Aseprite's Outline.
- Symmetry: mirrored copies of a hard pixel brush now land on the mirrored
  pixel. The copy was placed from the raw sample position, so depending on
  where in the pixel the pointer sat the mirror image could sit one pixel
  off its true reflection.

## 0.59.4 — 2026-10-01

- Menus: every row reserves the same column for a check mark, so toggling
  one no longer shifts its label and rows with and without checks line up;
  the title of the open menu stays highlighted while its submenus are
  open; and submenus open flush against the menu instead of a few points
  away from it.

## 0.59.3 — 2026-10-01

- Notifications no longer sit over the bottom-right panel for seconds:
  toasts now appear top-center over the canvas and a click dismisses one.
  A plain save reports in the status bar instead of a toast.

## 0.59.2 — 2026-10-01

- Hiding or showing a layer, collapsing a group and locking the palette
  now mark the document as unsaved (the file would open that way), while
  still not adding an undo step; putting the toggle back clears the mark.

## 0.59.1 — 2026-10-01

- Timeline: following the current frame only scrolls sideways; a tall
  layer list no longer jumps back to the top when the frame changes.

## 0.59.0 — 2026-10-01

- Animation. A document can now have any number of frames, edited in a new
  Timeline panel (Window ▸ Timeline, F10) modeled on Aseprite's: a tag row,
  a frame header and one row per layer with a marker per cel. Click a cel
  to go there, drag across the header to scrub and select a run of frames,
  drag a selected run (or Alt+drag) to move it, Ctrl+wheel to change the
  column width, double-click for properties, right-click for everything
  else. Every pixel layer keeps one picture per frame (a cel); cels can be
  linked so several frames share and edit one picture, given their own
  opacity, cleared, copied and pasted, and a layer marked Continuous links
  each new frame's cel to the previous one. New Frame (Alt+N) copies the
  current frame, New Empty Frame (Alt+B) starts blank, Alt+C deletes,
  Shift+P sets durations (with fps presets), and frames can be duplicated,
  reversed and dragged into a new order. Tags name a range of frames with
  a color, a direction (forward, reverse, ping-pong) and a repeat count;
  with Loop Tag on, playback, stepping and onion skins stay inside the
  tag under the current frame. Play with Enter (or the transport buttons),
  step with , and . and jump with Home / End. Onion skin (F3) shows the
  frames before and after, tinted red and blue, under (or over) the
  artwork, with the counts, opacity, fade, tints and an active-layer-only
  mode in the panel's gear popup. Every existing tool, filter, layer style
  and adjustment works per frame; whole-canvas resizes, crops, flips and
  rotations apply to every frame; undo and redo stay on the frame you are
  looking at. The timeline opens by itself when an animation is opened or
  a second frame is added.
- Aseprite files round-trip: `.ase` / `.aseprite` now open with every
  frame, frame durations, linked cels, per-cel opacity and z-index, tags
  (name, range, direction, repeat, color), continuous ("prefer linked
  cels") layers, layer colors and notes, tileset chunks with tilemap cels
  (as tilemap layers), slices, the palette and the pixel aspect ratio, and
  save back the same way, so a sprite made in Aseprite survives a trip
  through qsketch. Verified against sprites written by Aseprite itself.
  Layer Properties gained the color and notes fields (the color shows as a
  stripe on the row in Layers and the Timeline).
- Export Animation (File menu, Ctrl+Alt+Shift+A): animated GIF (an exact
  palette when the frames use at most 255 colors, so pixel art is not
  requantized), animated PNG, a numbered PNG sequence, a sprite sheet
  (strip or grid, with spacing) plus Aseprite-style JSON that game engines
  already read (frames with durations, tags, layers and slices), or MP4 /
  WebM video through ffmpeg when it is installed. Any of them at 1–16×
  nearest-neighbor scale, for all frames, the selected frames or one tag.
  Export Image to `.gif` writes an animated GIF for an animation.
- Import: animated GIFs and APNGs open as animations with their frame
  timings; File ▸ Import ▸ Frames from Files adds one frame per picture
  (into the active layer, or as a new document); Import Sprite Sheet cuts a
  sheet into frames with a live preview of the cut.
- `.qsk` stores the frames, tags and cels (frame 0 stays in `layers/NNN.png`,
  so older versions open the first frame). Timelapse snapshots never
  include onion skins.

## 0.58.0 — 2026-09-30

- Large brushes keep up with the pen: the stroke engine now fills big dabs
  and writes their pixels on all CPU cores, tile by tile, and a layer stroke
  writes the dabs of all the samples that arrive in one frame in a single
  pass instead of once per dab. On the benchmark machine a 500 px soft round
  went from 2.7 ms to 0.47 ms per input sample (about 6× faster), a 500 px
  hard round from 2.1 to 0.36 ms and a 400 px chalk tip from 1.4 to 0.28 ms;
  small brushes got a little faster too. The painted pixels are identical to
  before.

## 0.57.0 — 2026-09-30

- Tilemap layers (Layer ▸ Tilemap): a New Tilemap Layer, or Convert to
  Tilemap Layer on an existing pixel layer, cuts the canvas into cells the
  size of the grid (View ▸ Grid) backed by a shared tileset with identical
  tiles merged. Paint on a tilemap layer with any brush: when the stroke
  ends, the painted cells update their tiles and every other cell using
  those tiles follows, in every tilemap layer on that tileset; painting an
  empty cell makes a new tile. The Tile tool (Shift+T) stamps the tile
  picked in the new Tileset panel (optionally flipped), Alt or right-click
  clears cells and Ctrl+click picks the tile under the pointer. The cell
  grid shows while a tilemap layer is active. Tilemaps are undoable and
  saved in the `.qsk` (tilesets as PNG strips); Photoshop and Aseprite files
  get them as plain pixel layers, and cropping, resizing, rotating or
  flipping the canvas turns them into pixel layers. Convert to Pixel Layer
  drops the tile structure.
- The menu path hints in tooltips and messages ("File › Timelapse" and the
  like) use a character the interface font has, instead of one that drew as
  an empty box.

## 0.56.0 — 2026-09-30

- Slice tool (Shift+C): drag to add a named slice, drag one to move it,
  drag the selected slice's corners to resize it, double-click for its
  properties (name, bounds, a stretchable 9-slice center, a pivot point,
  outline color), Delete to remove it. Slices snap to the grid and guides,
  are undoable, follow crops, canvas and image resizes, rotations and
  flips, and are saved in the `.qsk` and in Aseprite files (slice chunks,
  with their color). View ▸ Rulers & Guides ▸ Show Slices keeps them
  visible with other tools. File ▸ Export Slices… writes each slice as a
  PNG plus `slices.json` with the rects, 9-slice centers and pivots.

## 0.55.0 — 2026-09-30

- RotSprite in Free Transform (the options bar's Smooth / Pixel /
  RotSprite choice): rotating or scaling pixel art enlarges it 8× with
  Scale2x first, which turns staircase edges into clean slopes, then picks
  whole pixels back out, so the result has hard edges and only the colors
  it started with. Very large selections fall back to fewer Scale2x passes
  to stay within memory.

## 0.54.0 — 2026-09-30

- Pixel aspect ratio (Image ▸ Pixel Aspect Ratio): square, double-wide
  (2:1) or double-tall (1:2) pixels, for art made for screens with
  non-square pixels. The canvas, brush cursor, rulers and grids follow it;
  Export Scaled writes the pixels at that shape; it is undoable, saved in
  the `.qsk`, and read from and written to Aseprite files.
- Dither ink (options bar for the Brush, Pencil and Eraser, and Brush
  Settings ▸ Transfer): 2×2, 4×4 or 8×8 ordered dither, or noise. Every
  pixel is painted fully or not at all, with a canvas-aligned pattern
  deciding which, so a soft edge becomes a dither gradient and 50% opacity
  a clean checkerboard.

## 0.53.0 — 2026-09-30

- Adjustment layers (Layer ▸ New Adjustment Layer): Brightness/Contrast,
  Levels, Curves, Hue/Saturation and Color Balance as layers that change
  everything below them (within their group) without touching those
  pixels. Each comes with a reveal-all mask that painting always goes to:
  paint black to keep the adjustment off an area. Opacity, blend mode and
  clipping (to adjust one layer only) work as for any layer. Click the
  layer's half-circle icon, or Layer ▸ New Adjustment Layer ▸ Adjustment
  Layer Settings…, to change the settings with a live preview (Levels and
  Curves show the histogram of what lies below). Merge Down bakes the
  adjustment into the layer below; flattening and exporting apply it.
  Saved in the `.qsk`; Photoshop and Aseprite files leave them out (Save As
  says so).

## 0.52.0 — 2026-09-30

- Layer styles (Layer ▸ Layer Style ▸ Layer Style…, or the Layers panel's
  context menu): drop shadow, outer glow, stroke (outside, inside or
  centered), color overlay and inner glow, each with its own switch and
  settings, previewed live on the canvas. Effects are drawn by the
  compositor from the layer's (masked) shape and never change its pixels;
  styled copies are cached and re-rendered only around the tiles a stroke
  touches, so painting on a styled layer stays quick. An "fx" mark on the
  layer row opens the dialog. Copy / Paste / Clear Layer Style work on
  every selected layer. Styles are undoable, saved in the `.qsk`, and
  included in exports and flattening; Photoshop and Aseprite files leave
  them out (Save As says so).

## 0.51.0 — 2026-09-30

- Timelapse (File ▸ Timelapse): Record Timelapse captures a small snapshot
  of the picture after every edit (a worker thread encodes it, so strokes
  never wait). The frames are saved inside the `.qsk` and survive autosave,
  recovery and backups; recording resumes when the file is reopened. Export
  as a looping animated GIF (holding the finished picture for two seconds)
  or as numbered PNG frames for a video editor; exports run in the
  background with progress in the status bar. A red REC counter in the
  status bar and a Timelapse row in the Info panel show what is recorded.
  Very long recordings are thinned to at most 3000 frames. Preferences ▸
  General can start recording in every new document and sets the frame
  size and playback speed.

## 0.50.0 — 2026-09-30

- Reference panel (Window ▸ Reference): open a picture to draw from and keep
  it beside the canvas. Drag to pan, wheel to zoom about the pointer, Fit /
  100%, flip it horizontally, view it in grayscale to judge values, and
  click it to pick a color (Alt+click sets the background color). The last
  picture is reopened next session.

## 0.49.0 — 2026-09-30

- Rulers (View ▸ Rulers & Guides ▸ Rulers, Ctrl+Shift+R) along the top and
  left of the canvas, in document pixels, with the pointer tracked on both.
- Guides: drag from a ruler onto the canvas to add one, drag a guide with
  the Move tool (or Ctrl held with any tool) to move it, and drop it back on
  the ruler to remove it. The shape, marquee, crop, move and gradient tools
  snap to guides (Snap to Guides, Ctrl+Alt+;); Guides (Ctrl+;) hides them,
  Lock Guides freezes them, Clear Guides removes them. Guides are saved in
  the `.qsk` and follow autosaves and backups.

## 0.48.0 — 2026-09-30

- Ctrl+Tab / Ctrl+Shift+Tab cycle through the open documents (Window ▸ Next
  / Previous Document).
- Window ▸ Arrange lays every open document out at once: Side by Side,
  Stacked, Grid (rows of two) or back to All in Tabs. Documents are pulled
  in from floating windows and other leaves.
- File ▸ Quick Export (Ctrl+Alt+E) writes the flattened image to wherever
  Export Image last wrote this document, with no dialog; the first time it
  asks and remembers the answer.
- Workspace layouts survive arranging: documents are now taken out of the
  saved layout one tab at a time (egui_dock's bulk removal could orphan a
  subtree, which then crashed the next split), a saved layout that is
  structurally broken falls back to the default instead of crashing, and a
  leaf that was never shown no longer poisons the layout file with `null`
  coordinates that made the whole layout fail to load.

## 0.47.0 — 2026-09-29

- Drawing on a document in another dock leaf (two images side by side) now
  makes it the active document: Layers, History and the menus follow the
  image being edited, so a rectangle drawn on the other image can be undone
  right away. egui_dock only moved its focus on a click, never on a drag,
  and the workspace re-applied that stale focus every frame.
- Status bar shows the file's size on disk after the dimensions ("~" once
  the document has unsaved changes); the Info panel has a Size row too.
- `.qsk` files carry lightweight statistics: when the document was started,
  total work time (the clock pauses after 30 s without input), edits and
  saves. Shown in the Info panel; autosaves and backups keep them.
- Dialog windows (Preferences, filters, Liquify) draw their own title row:
  the close button fills red under the pointer, like the main window's,
  instead of egui's hairline X that gave no hover feedback.
- Menu titles butt against each other, so there is no dead gap between
  File, Edit, View… that highlights nothing and swallows a click.
- UI polish pass: controls keep a hairline outline in every state and no
  longer swell a pixel on hover (egui's default hover expansion is off, and
  the outline width is the same at rest, hovered and pressed, so nothing
  shifts under the pointer); icon buttons and toggles are drawn at a fixed
  size with a proper hover box and accent frame when on; the hover outline
  lightens so it reads as a state change rather than a blur.
- Brush Settings tip dial: the arrow sets the angle, the two dots on the
  short axis set the roundness, and each handle can be grabbed precisely
  (it lights up under the pointer and stays grabbed for the whole drag);
  Shift snaps to 15° / 5 %.
- File managers show a `.qsk`'s picture as its icon. Windows: a thumbnail
  provider shell extension (`qsketch_thumb.dll`, new `qsketch-thumb` crate)
  reads the preview stored in the file; the installer registers it, and
  Preferences ▸ General ▸ Explorer (or `regsvr32`) registers it for portable
  copies without administrator rights. Linux: the tarball installs a MIME
  type and a freedesktop thumbnailer that runs `qsketch --thumbnail`.
- Fixed a crash at launch after a document tab had been floated into its
  own window: the empty window survived in the saved layout (documents never
  do) and egui_dock panicked drawing it. Such windows are now dropped when
  the layout is saved, loaded, or the last document in one is closed.
- Clicking a document tab that is already the active tab of an unfocused
  leaf now focuses that leaf too, so the panels switch to it.
- Info panel scrolls when its rows outgrow the panel.
- README: new preview image and an updated feature tour.

## 0.46.0 — 2026-09-29

- Options bar: clicking the brush preset's name opens a quick list of
  presets to switch to; the sliders icon next to it opens the full Brush
  Settings panel. The name no longer jitters on hover (its frame used to
  appear only when hovered, growing the button by its stroke).
- Line tool: the drag preview shows the stroke that will be drawn, in the
  paint color: the exact pixels for a hard round tip, otherwise a band of
  the brush's width, instead of a 1 px line.

## 0.45.3 — 2026-09-29

- Options bar: the chip after the tool name shows the brush preset's name
  ("Hard Round", "Pixel", …) instead of only its tip shape ("Round"),
  which read like a tool that does not exist. The tip shape is in its
  tooltip.

## 0.45.2 — 2026-09-28

- Brush Shift+click straight lines are back to any angle, as in Photoshop
  and Aseprite; only Shift+Ctrl snaps them to the fine step, and the
  preview follows the same rule. The Line and Gradient tools keep Shift =
  45° and Shift+Ctrl = fine step.

## 0.45.1 — 2026-09-28

- The Shift+click straight-line preview for brushes now snaps with Shift
  (45°) and Shift+Ctrl (fine step) the way the click does, so it shows
  where the line will land.

## 0.45.0 — 2026-09-28

- **Shift+Ctrl angle snap.** While Shift constrains a line to 45° steps,
  adding Ctrl snaps it to a finer step instead, 15° by default and
  adjustable in Preferences ▸ Canvas ▸ Fine angle snap (1°–90°). Applies
  to the Line tool, the Gradient tool and Shift+click straight brush lines.

## 0.44.4 — 2026-09-27

- Ctrl+Shift+V often did a plain paste. With an image on the clipboard the
  chord is only seen when V is released, and Shift was read from that
  release, where it is usually already up. Shift is now remembered for the
  whole Ctrl hold, so the order the keys come up in no longer matters.
  Edit ▸ Paste in Place was never affected.

## 0.44.3 — 2026-09-26

- Paste in Place landed at the top-left corner some of the time. The OS
  clipboard's copy of the image won over qsketch's own whenever the two did
  not match exactly, and the OS copy carries no origin; on Windows the
  hand-off to the OS clipboard also fails now and then when another app
  holds it, leaving an older image there. qsketch's copy now wins unless
  the OS clipboard holds a genuinely different picture (copied elsewhere
  since), and an image without an origin says so in a toast.

## 0.44.2 — 2026-09-26

- The 0.44.1 Angular rework is reverted: Angular is back to 0.44.0's
  square corners with small chamfers, flat 1 px outlines and tight
  spacing. The group folder glyph stays centered in its row.

## 0.44.1 — 2026-09-26

- Angular shape, second pass, after the showscanner look: low boxes (tool
  option chips, icon buttons and toggles, swatches, pills) are
  parallelograms leaning right; taller plates (layer, brush and history
  rows, the update dialog) get one large chamfer on the top-right corner;
  controls, windows and menus carry a heavy 1.5 px ink outline; panel tabs
  are uppercase captions; the active layer's edge bar is thicker.
- Layers panel: the folder glyph of a group sits centered in its shorter
  row instead of hanging low.

## 0.44.0 — 2026-09-26

- **Angular shape option** (Preferences ▸ Interface ▸ Shape): square
  corners with small chamfers on rows and boxes, flat 1 px outlines on
  every control, no shadows, and tighter spacing throughout: menus, tabs,
  dialogs, tool options chips, toasts, the title strip and the panels. The
  original look stays as "Rounded".
- Layers panel: the active layer is a solid accent tint with an accent bar
  on its left edge, and other selected layers a lighter accent, instead of
  the faint widget selection color. Rows are tighter: layer rows are just
  tall enough for the thumbnail (which keeps its size) and group rows,
  which carry only a folder glyph, are shorter still.

## 0.43.4 — 2026-09-26

- Layers panel: the Lock row's three buttons (transparency, layer, clipping
  mask) did nothing when clicked. The toggle flipped its value but never
  reported a change, so the layer property was never written. Toggles now
  also show their on state with an accent frame instead of only a brighter
  glyph, which was invisible on tinted themes.

## 0.43.3 — 2026-09-25

- Color panel: the picker square and hue strip respond on the press itself
  instead of waiting for a release or for a drag to get going.

## 0.43.2 — 2026-09-25

- **Launch flicker fixed on Windows.** Two causes: eframe kept restoring a
  window state saved by pre-0.43 versions (a stale "maximized" flag) over
  the geometry qsketch now provides, and creating a window hidden and
  maximized makes winit show it, blank, on every style update during setup.
  That stale entry is removed once, the window is no longer created
  maximized on Windows, and it is DWM-cloaked from the moment the app has
  its handle: maximized and painted while invisible, then uncloaked after
  frames at the final size have been presented. Verified with screen
  capture: no blank frames on any launch.

## 0.43.1 — 2026-09-25

- Startup trace: for the first six seconds after launch, every change to
  the window's size, position, scale, focus or maximized state is written to
  `startup-trace.log` in the config folder, to pin down launch flicker on
  machines we cannot watch.

## 0.43.0 — 2026-09-25

- **No more flicker on launch.** The window's last size, position and
  maximized state are remembered in settings.toml and handed to the window
  before it is shown, so the first painted frame is already the right
  geometry. Previously the window appeared and was then resized, and each
  resize flashed a cleared frame.
- **Startup animation** (Preferences ▸ Interface ▸ Startup animation, on by
  default): the icon and wordmark on the theme background for a moment,
  then a dissolve into the workspace. Any key or click skips it.

## 0.42.1 — 2026-09-25

- Update dialog: when several releases are skipped, What's New lists every
  one of them, newest first, each under its version and date, instead of
  only the latest release's notes. (The update manifest now carries the
  changelog history.)
- Brush Settings: the Anti-aliasing and Pixel-perfect boxes sit one per row
  in the left column instead of spilling into the page beside it.

## 0.42.0 — 2026-09-25

- **File ▸ Export Tileset…** cuts the picture on the tile grid (View ▸
  Grid size), keeps one copy of every distinct tile (flipped uses fold onto
  the same tile, with Tiled-style flip bits), and writes the sheet PNG plus
  a `.csv` and `.json` map of which tile each cell uses. The empty tile is
  always id 0.

## 0.41.0 — 2026-09-25

- **Snap to Grid** (View ▸ Grid, `Ctrl+Shift+;`): marquee, rectangle,
  ellipse, line, gradient, crop and move drags land on the tile grid's
  lines. Brushes never snap.
- **Tiled Mode** (View ▸ Tiled Mode: across, down or both): the document
  repeats around itself on the canvas, slightly dimmed, so seamless tiles
  can be judged while painting.
- **File ▸ Export Scaled** at 2×, 3×, 4× or 8× with nearest-neighbor
  sampling, so pixel art exports crisp.

## 0.40.0 — 2026-09-25

- **Pixel-perfect freehand** for hard round tips (Pencil options, the
  "stairs" toggle; also in the brush's More menu and Brush Settings): the
  doubled corner pixels a hand-drawn 1 px line leaves at every turn are
  dropped, so lines come out as clean 8-connected chains. On by default for
  the Pixel preset.
- **Shading ink** for the Brush and Pencil (the "stack" toggle in the
  options bar, shown when the document has a palette): pixels under the
  brush step one slot along the palette ramp instead of taking the
  foreground color. Select a run of slots in the Palette panel to use it
  as the ramp (the whole palette otherwise); the arrow next to the toggle
  flips the direction. Each pixel steps once per stroke.

## 0.39.0 — 2026-09-25

- **Palette panel** (Window ▸ Palette): the document's own color palette,
  saved in the `.qsk`. Click a slot for the foreground, right-click for the
  background, Shift+click to select a run, drag to reorder, edit a slot in
  place, ramp between the two ends of a selection (Oklab, so the middle
  never goes muddy), sort by hue or lightness, build one from the image
  (median cut, 4–256 colors), and load / save `.gpl`, `.hex`, `.pal`,
  `.act`, `.aco`, PNG strips and Aseprite files. Presets: PICO-8, Sweetie 16,
  DawnBringer 16/32, Endesga 32, Commodore 64, CGA, Game Boy, grayscale.
- **Lock to Palette** (Image ▸ Palette, or the padlock in the panel): the
  indexed-color workflow. Every edit snaps to the palette when it is
  committed, whatever painted it, and the foreground / background colors
  always come from the palette. Undo takes palette edits back like any
  other change.
- **Image ▸ Palette ▸ Index Colors…** converts the whole document to a
  palette (the document's, or one generated from the image) with optional
  Bayer / noise dither, then adopts and locks it. **Snap to Palette…** does
  the same for the selected layers only, without changing the mode.
- **Image ▸ Adjustments ▸ Replace Color…** swaps the foreground color for
  the background one everywhere it appears, with a tolerance and soft edges.
- Indexed Aseprite files now open with their palette, locked.

## 0.38.0 — 2026-09-25

- **Liquify** (Filter ▸ Liquify…): push, twirl (both ways), pinch, bloat and
  reconstruct the picture with a brush, previewed live on the canvas and
  committed as one step on OK. Brush size and strength sliders, pen pressure
  scales the strength, the selection limits what moves, Reset starts over.
- History panel: the snapshot row shows a thumbnail of the document as it
  was opened or last saved.
- Layers panel: the eye in the visibility box is smaller; making a layer
  inside a collapsed group active (from the canvas, a shortcut, undo) opens
  its groups and scrolls to it.

## 0.37.2 — 2026-09-25

- Alt+wheel is back to zoom: Alt belongs to the color picker. Ctrl+wheel
  keeps resizing the brush. A settings file from 0.37.1 that had Alt on brush
  size is put back once; any other choice is kept.

## 0.37.1 — 2026-09-25

- **Ctrl+wheel and Alt+wheel resize the brush** of the current tool (wheel
  up = bigger), in the same steps as `[` and `]`. Both are the new defaults
  and stay changeable in Preferences ▸ Canvas, where "Brush size" is now a
  choice for any wheel chord; a setting you had changed yourself is kept.

## 0.37.0 — 2026-09-25

- **Smudge tool**: drags the colors under the brush along with the stroke,
  like a finger through wet paint. Opacity is the strength: at 100% the
  brush never fades and never picks up new paint; lower values blend as they
  go. Honors the selection and transparency lock.
- **Clone Stamp** (`S`): Alt+click sets a source point, then painting copies
  pixels from there, transparency included, through any brush shape, flow and
  opacity. *Aligned* keeps the source-to-brush offset between strokes;
  *Sample all layers* copies from the whole picture instead of the active
  layer. A crosshair marks the source.

## 0.36.0 — 2026-09-25

- **Layer masks.** Layer ▸ Layer Mask ▸ Reveal All / Hide All / From
  Selection adds a Photoshop-style mask; its thumbnail sits beside the layer's
  in the Layers panel, and clicking it makes the brush, pencil and eraser paint
  the mask instead of the pixels (white reveals, black hides; the eraser paints
  the background color's gray). Disable/Enable (`Shift+Ctrl+M`, shown with a
  red slash), Apply and Delete round it out. Masks are stored in `.qsk`, read
  and written as Photoshop user masks in `.psd`, baked into pixels for
  Aseprite files, and follow the layer through Move, flips, rotations, Image
  Size, Canvas Size and Crop. Merge Down bakes both masks in. Shared canvases
  sync masks too.

## 0.35.0 — 2026-09-25

- **Curves** (Image ▸ Adjustments ▸ Curves…, `Ctrl+M`): a Photoshop-style
  tone curve per channel with the histogram behind it. Click to add a point,
  drag to bend, right-click a point to remove it. Points are joined by a
  monotone spline, so the curve never overshoots and posterizes between them.
- **Color Balance** (`Ctrl+B`): cyan↔red, magenta↔green and yellow↔blue for
  shadows, midtones and highlights separately, with Preserve Luminosity so the
  result is a tint rather than a brightening.

## 0.34.2 — 2026-09-25

- History panel: a Photoshop-style **snapshot row** at the top holds the
  document as it was opened (refreshed on every Save). Click it to go back
  there as a normal, undoable step, however long the history has grown and
  however many old states have been trimmed. The footer now says when the
  oldest states are being dropped.
- The default undo limit is 400 states (was 100); the slider goes to 2000.
  States are copy-on-write snapshots, so a long history costs little memory.

## 0.34.1 — 2026-09-25

- Painting and the shape tools now refuse a hidden layer at the press, including
  a layer inside a hidden or locked group; before, a stroke could land on a
  layer nobody could see.
- The Layers panel visibility control is a quiet eye in a box, empty when the
  layer is hidden; press still toggles at once and dragging across several
  still sets them all.
- A shared canvas's dot now reports the link: green while someone else is
  drawing, grey when connected but idle, and gone while Leyline is not
  connected.
- A click with a selection tool outside the selection clears it even with a
  little pointer wobble (the threshold is a few screen pixels, not half a
  document pixel), and a tiny lasso counts as a click too.

## 0.34.0 — 2026-09-23

- **Draw together over Leyline.** File ▸ Share via Leyline… sends the current
  canvas to a contact or group and keeps it in sync while everyone paints; Join
  opens a conversation's shared canvas as a new tab. A shared tab wears the
  conversation's colored dot, the status bar lists who else is drawing, and the
  other people's pointers show on the canvas with their name and tool, like
  Leyline's own sketchpad. Leyline (0.7.41 or newer) must be running on the same
  computer; it carries the changes, so they reach the group, queue for whoever
  is offline, and replay for whoever joins later. What travels is committed
  pixels (the tiles a stroke changed, plus the layer stack when it changes),
  and what comes back is slotted under your own undo history — undo only ever
  takes back your own marks. Set `QSKETCH_LEYLINE_PORT` if Leyline's link is
  not on its default port.
- The Layers panel's visibility eye is now a **checkbox** (a ticked box is a
  visible layer). Pressing one still toggles it immediately, and dragging
  across others still sets them all the same way.

## 0.33.0 — 2026-09-23

- Select ▸ Modify, the set every other editor has: **Expand…** and
  **Contract…** grow or shrink the selection by a number of pixels,
  **Border…** keeps a band of a given width centered on the current edge,
  **Smooth…** rounds off corners and drops specks, **Feather…** moved in here
  (same `Shift+F6`), **Sharpen** drops feathered and anti-aliased edges, and
  **Remove Holes** selects the pockets enclosed by the selection. Expand and
  contract measure true Euclidean distance, so a circle grows into a circle
  rather than an octagon, and the new edge is anti-aliased.
- **Select ▸ Reselect** (`Ctrl+Shift+D`) brings back the selection you last
  cleared.

## 0.32.1 — 2026-09-23

- Fixed: Fullscreen (F11) left the strip where the taskbar sits uncovered on
  some desktops. qsketch now checks what the window manager actually did: if
  the window does not cover the monitor it asks again, and failing that puts
  the window over the whole screen itself.
- Fixed: the first F11 of a session did nothing (0.31.1 regression). The
  window reports itself as fullscreen at startup even when it plainly is not,
  and trusting that inverted the first toggle.

## 0.32.0 — 2026-09-23

- Fixed: a shortcut bound to the mouse wheel also moved the canvas. Binding
  Ctrl+Wheel Up to a bigger brush, for instance, resized the brush and zoomed
  or scrolled at the same time, because the canvas reads the raw input the
  shortcut layer had only partly cleared. A wheel chord bound to a command now
  belongs to that command alone.
- The mouse wheel is configurable per modifier. Preferences ▸ Canvas has a row
  each for Wheel, Shift+wheel, Ctrl+wheel and Alt+wheel, set to Zoom, Scroll
  up/down, Scroll left/right or Nothing, replacing the old two-mode choice.
  Existing settings migrate to the same behavior they had. When several
  modifiers are held, the most specific wins: Ctrl, then Alt, then Shift.

## 0.31.1 — 2026-09-23

- Fixed: Fullscreen (F11) could leave an unpainted strip along the bottom
  instead of extending the window down. The new size arrives from the window
  manager a moment after the request, and an otherwise idle window kept
  showing the frame it drew at the old size; qsketch now keeps painting
  across the transition (same for maximize and restore). F11 also reads the
  window's real state, so it stays in step when the window manager changes
  fullscreen behind the app's back.
- Secondary and "greyed out" text is readable on tinted themes. The dim text
  color now targets 7:1 contrast against its panel rather than the 4.5:1
  minimum, weak text no longer fades halfway into the panel (which washed out
  on a pink or other mid-tone chrome), and hidden layers are drawn in the
  palette's dim color instead of a fixed gray that ignored the theme.

## 0.31.0 — 2026-09-23

- The update dialog reads properly: the new version stands out, the release
  notes sit in their own panel as bullet points instead of one cramped
  paragraph, the panel grows with the window rather than clipping mid-
  sentence, and the buttons are separated from the text.
- Fixed: Hue/Saturation (and every other filter dialog) could go wrong after
  a while — the preview stopped following the sliders, or the wrong layer
  changed. A filter preview lives in the working image, so painting or
  changing layers underneath it baked the preview into that edit and the next
  slider move filtered an already-filtered image. Now the canvas is
  navigation-only while a filter dialog is open, the preview is taken off
  before anything else commits, and the dialog tracks its layers by identity
  so adding or deleting a layer can't point it at the wrong one.
- Filter dialogs follow the Layers panel: pick a different layer and the
  dialog re-targets it, with Levels re-reading its histogram.

## 0.30.0 — 2026-09-23

- Levels (Image ▸ Adjustments ▸ Levels…, Ctrl+L), Photoshop style: a
  histogram of the selected layers, per-channel (RGB / Red / Green / Blue)
  input black, gamma and white, output black and white, Auto (0.1% clip per
  channel) and Reset, with live preview.
- Brightness/Contrast now previews live like Hue/Saturation and the filters,
  and remembers its last settings.
- Shortcuts can be bound to the mouse wheel (Wheel Up / Wheel Down, with any
  modifiers, e.g. Shift+Wheel Up) and the thumb buttons (Mouse 4 / Mouse 5).
  Roll the wheel or press the button while capturing a shortcut in
  Preferences ▸ Keyboard Shortcuts. A bound wheel chord no longer zooms or
  scrolls the canvas as well.
- Preferences ▸ Canvas ▸ "Tint selected area": shades the selected pixels
  with a chosen color and strength, only while a selection tool (or Move) is
  active or always. Off by default.
- Every filter dialog now opens with a plain-language line saying what the
  filter does and what its knobs mean, so you don't have to guess from the
  name (Dust & Scratches, High Pass, Offset and friends).
- The Layers panel explains itself on hover: the blend mode (each mode in the
  list has its own description), opacity, transparency lock, layer lock and
  clipping mask.
- Fixed: Dust & Scratches did nothing at its default settings, because its
  default threshold was high enough to protect the whole image. It now
  defaults to a threshold that actually cleans specks.
- Fixed: a crash when the active layer changed to one with pixels while the
  layer flash was on (debug builds), and the same latent bug in the new
  selection tint.
- Select Layer Content now has a default shortcut, `Ctrl+Alt+A`.
- A test now checks that every filter changes a test image at its default
  settings and that no two filters give identical results.

## 0.29.0 — 2026-09-20

- Selection feathering, Photoshop style. The marquee and lasso tools have a
  Feather field in the options bar that softens new selections by that many
  pixels, and Select ▸ Feather… (Shift+F6) softens the current selection with
  a Gaussian falloff (sigma = radius / 2). Everything that honors partial
  selection — painting, fills, filters, transforms — fades across the
  feathered edge; the marching ants follow the 50% line.

## 0.28.0 — 2026-09-20

- Save As can now target any format qsketch writes: qsketch `.qsk`, Aseprite
  `.ase`/`.aseprite`, Photoshop `.psd`, or a flat PNG / JPEG / WebP / BMP /
  TGA / TIFF. Saving to a format that can't hold everything (layers in a flat
  image, transparency in JPEG/BMP, the selection, clipping masks or blend
  modes Aseprite lacks) first shows what will be lost; once accepted for a
  path, plain Save there doesn't ask again. Save on a document opened from a
  PNG writes the PNG back instead of demanding a `.qsk`.
- Aseprite `.ase`/`.aseprite` files open and save. Reading handles 32-bit
  RGBA, 16-bit grayscale and 8-bit indexed sprites, raw and zlib cels, linked
  cels, groups (nesting preserved), layer visibility / lock / collapsed state,
  opacity and every Aseprite blend mode. Multi-frame sprites open on frame 1
  with a note (the parser already keeps all frames, tags and durations for
  the upcoming animation work). Writing produces a single-frame RGBA sprite
  with groups, trimmed compressed cels and a palette built from the art.
- Opening a file now reports anything the import had to drop (frames,
  tilemap layers) as a note instead of silently.

## 0.27.3 — 2026-09-20

- Layers: press an eye and drag across other layers' eyes to show or hide
  them all in one sweep, Photoshop style. Every eye the pointer crosses takes
  the state the first one switched to. The eye now flips on press rather
  than on release.

## 0.27.2 — 2026-09-20

- Elliptical Marquee: while dragging, the preview is the ellipse the marquee
  will actually select, pixel for pixel (like the Ellipse shape tool), instead
  of its bounding rectangle. Both marquees' previews now also honor the Shift
  square/circle constraint while dragging, not only on release.

## 0.27.1 — 2026-09-20

- Canvas auto-scroll is slower and precise: it starts at a crawl and builds
  up to full speed over ~0.8 s of holding at the edge, the inner band responds
  quadratically (a light touch barely moves, the last few points before the
  edge go full speed), it eases down as the zoom climbs, and the top speed is
  a slider under Preferences ▸ Canvas (default 240 pt/s, was a fixed 900).

## 0.27.0 — 2026-09-20

- Fixed: Ctrl+= / Ctrl+- also scaled the whole UI (egui's built-in zoom) on
  top of zooming the canvas. Only the canvas zooms now; the UI scale stays
  under Preferences ▸ Interface.
- Fixed: the Polygonal Lasso only ever took its first vertex. The canvas
  dropped every press while a tool session was open, and the polygon's session
  stays open between clicks; clicks now reach the lasso until it closes.
  Holding Ctrl snaps the rubber band back to the first vertex and Ctrl+click
  closes the loop, alongside Enter, double-click and clicking the first vertex.
- Selection Brush: a new tool in the selection group that paints selection
  the way SAI's SelPen does. Strokes add to the selection; the Deselect toggle
  in the options bar (or holding Alt) makes them take away, like SelErs. It
  has its own brush (size, hardness, opacity, flow, pressure, stabilizer,
  symmetry, tip shape via Brush Settings), the selection updates live under
  the stroke, and each stroke is one undo step. No default shortcut: bind one
  under Preferences ▸ Keyboard Shortcuts.
- Canvas: auto-scroll at the edges. Dragging a marquee, lasso, shape, transform box or a
  Move-tool drag against (or past) the edge of the view scrolls the canvas in
  that direction, so a selection can grow past what is on screen when zoomed
  in. Ramps up over the last 28 points before the edge; brush strokes never
  scroll. Preferences ▸ Canvas ▸ "Auto-scroll at edges" turns it off.

## 0.26.3 — 2026-09-19

- Shortcuts: the Move tool now defaults to `A` (was `C`) and the Ellipse tool
  to `C` (was `Alt+U`). Existing custom bindings are untouched; use Reset in
  Keyboard Shortcuts to pick up the new defaults.

## 0.26.2 — 2026-09-19

- Transform: the pointer turns into a curved rotate arrow wherever a drag
  would rotate — the band just outside a Freeform transform box or the
  selection box (off the handles), anywhere in Rotate mode, and while a
  rotation is in progress — so it is clear a drag there rotates rather than
  deselects. Past the band the tool's own cursor shows, since a press there
  commits the transform and starts a fresh marquee.

## 0.26.1 — 2026-09-19

- Updater: a check that cannot reach the update server no longer opens an
  "Update problem" dialog. It retries in the background (four more rounds,
  30 s apart, each with its own ~15 s of retries, about three minutes in
  all); a check you started says so once in the status bar, and only when
  every retry fails does a short message appear there. The dialog remains for
  a download that fails, since it offers the retry and manual routes.
- Status bar: system messages show centered in the bar for eight seconds.

## 0.26.0 — 2026-09-19

- New Polygonal Lasso tool (Shift+L, next to the Lasso): click to place
  vertices, the edge to the pointer follows; click the first vertex,
  double-click or press Enter to close, Backspace removes the last vertex,
  Escape cancels. Shift / Alt add, subtract or intersect as with the other
  selection tools. A tool added in an update now appears next to its
  neighbor in a saved tool order instead of at the end of the strip.

## 0.25.6 — 2026-09-19

- Selection tools: Shift (add), Alt (subtract) and Shift+Alt (intersect) are
  read live throughout a marquee or lasso drag and at release, so letting a
  modifier go and pressing it again mid-drag, or pressing it while the pointer
  is still, works the same as holding it from the start. Shape drags read
  their constrain modifiers live the same way.

## 0.25.5 — 2026-09-19

- Quick rotate (hold Q and move the pen) works again with the pen up; 0.25.4's
  lifted-pen guard now applies only to paint strokes.

## 0.25.4 — 2026-09-19

- Lifting the pen no longer stamps a full-size dot at the end of a tapered
  stroke. Windows keeps sending mouse moves for the pen after the tip is up,
  and once the pen's pressure was gone that motion was painted at the mouse
  pressure; a stroke now ignores mouse motion while a pen in proximity is
  lifted.

## 0.25.3 — 2026-09-19

- Brush smoothing no longer cuts the corners of fast, sharp turns or stops a
  stroke short of the pointer. The filter now works on distance moved rather
  than on sample count, so the lag behind the pointer is a bounded few screen
  pixels (about 2 px at the default 20 %, 44 px at 100 %) however fast the
  hand moves or however often the mouse or pen reports, and the stroke is
  completed to where the pointer stopped on release. The smoothing length
  follows the zoom, so a zoomed-in canvas smooths over fewer document pixels.

## 0.25.2 — 2026-09-18

- Brush Settings panel: Escape closes it when it is a floating window. Docked
  in a column it stays, and a text box with focus takes the first Escape.

## 0.25.1 — 2026-09-18

- Updater: a manifest fetch that fails on the network (a DNS lookup that has
  not come back yet after waking, a dropped handshake) is retried for about
  15 seconds with a growing pause instead of 1.5 seconds, so a brief outage no
  longer ends in an "Update problem" dialog.

## 0.25.0 — 2026-09-18

- Brush Settings panel: the brush name in the header is now a text box. Enter
  (or leaving the box) renames the live brush and the preset it was loaded
  from; a name another preset already uses is refused with a note.
- Brush Settings panel: a new "Apply to preset" button (floppy icon) writes the
  settings being edited back into the preset of the same name, so a tweak can
  be kept without saving a copy. Every painting tool (brush, pencil, eraser)
  keeps its own size, hardness and other settings, as before.

## 0.24.2 — 2026-09-18

- Layers panel: right-clicking a layer row selects it (highlights it and makes
  it the active layer) before the context menu opens, instead of only once a
  menu item is picked. A right-click on a row inside a multi-selection keeps
  the selection and makes that row the active one.

## 0.24.1 — 2026-09-18

- Layers panel: the layer list's scroll bar sits on the left edge and is always
  shown as a solid, pen-sized track and handle instead of egui's thin bar that
  fades out on the right. Dragging the handle scrolls, tapping the track jumps.
- Layers panel: with the blend mode box focused, Up / Down now actually step
  through the modes; before, egui's focus navigation grabbed the keys first
  and moved focus to a neighboring control.

## 0.24.0 — 2026-09-18

- Layers panel: dragging a layer to the top or bottom edge of the list scrolls
  it, and the mouse wheel scrolls it during the drag, so a layer can be dropped
  anywhere in a long stack. The wheel also nudges the Opacity slider while the
  pointer is over it (1 % a notch, 10 % with Shift), and with the blend mode
  box focused Up / Down step through the modes without opening it.
- Color panel: the picker takes the panel's full height instead of stopping at
  a square, so a tall panel no longer leaves the bottom empty.
- Shift held with the pencil, brush or eraser previews the straight line a
  click would draw from the end of the previous stroke to the pointer. The
  pencil (and eraser) outline the exact pixels, Aseprite-style; a soft or
  anti-aliased tip shows a hairline along the path.
- Ctrl+drag inside any floating box now stamps a duplicate, not only a moved
  selection: a paste (Ctrl+V / Ctrl+Shift+V) or a Free Transform box is
  committed where it sits, its opaque pixels become the selection, and a copy
  lifts off. Ctrl on a handle still jumps into Deform.

## 0.23.1 — 2026-09-17

- 0.23.0 shipped Ungroup on Ctrl+Shift+U, which Desaturate already held;
  Ungroup is Ctrl+Alt+G.

## 0.23.0 — 2026-09-17

- View ▸ Grid: an Aseprite-style tile grid over the canvas, every 4, 8, 16,
  32, 64 or a custom number of pixels, toggled with Ctrl+Shift+G (Ungroup
  moves to Ctrl+Alt+G). It follows the view's rotation and hides once the
  cells would be smaller than 4 screen pixels. Also under Preferences ▸
  Canvas.
- The mouse wheel steps the toolbar's value bars (Size, Opacity, Flow,
  Hardness, the shape tools' Thickness…) while the pointer is over them: one
  unit for whole numbers, a hundredth of the range otherwise, a tenth of the
  value on logarithmic ranges. The wheel is taken, so nothing behind them
  scrolls.
- The Color panel is split side by side: the picker square and hue strip on
  the left, the sliders, hex field and recent colors on the right, so the
  picker gets the panel's full height.

## 0.22.0 — 2026-09-17

- The pencil is a pixel-art pencil. A hard-edged dab now lands on the pixel
  grid — centered on the pixel under the pointer for odd sizes, on the corner
  for even ones — so a 1 px pencil always fills exactly the pixel it is over.
  Zoomed in, the pointer could sit on the corner between four pixels where
  nothing was within reach: the cursor showed no pixel and a click painted
  nothing.
- The pencil cursor paints its pixels in the foreground color, at the
  stroke's opacity, so the change is on the canvas before the click; the
  outline stays. The eraser keeps to the outline.
- Hard-edged strokes step the pixel grid one pixel at a time (Bresenham), so
  a diagonal is a thin 8-connected line instead of a staircase of doubled
  corners. Shift+click lines and the Line tool do the same.
- The Eraser's tool options gain the Anti-aliasing switch the Pencil has, so
  a pixel eraser is one click away.

## 0.21.0 — 2026-09-17

- Edits still in flight can no longer be caught out by a change to the layer
  list. A paste or transform box, a text placement and a stroke each pointed
  at their layer by position and drew their preview into the working image;
  adding, duplicating, deleting, grouping, merging or reordering layers (or
  Cut, Select All, Crop, a nudge, a dialog) while one was up would aim it at
  the wrong layer — a deleted layer under a text placement was a crash — and
  snapshot the preview into history, where Esc could no longer take it back.
  Every such action now lands the pending edit first, the way filters already
  did; a History-panel jump discards it, like Undo. Layer Properties keeps its
  layer by id, so it can no longer rename a different layer.
- Hovering a compact button (Preferences ▸ "Reset all to defaults", the
  Navigator's Fit / 100% / 200%, History's Clear…) no longer nudges the
  content under it. egui's small button drops its vertical padding but still
  adds the hover outline to its frame, so it grew two pixels on hover.
- The transform box remembers the Smooth / Pixel choice across transforms
  and restarts.

## 0.20.0 — 2026-09-17

- The pencil shows the pixels it is about to paint. Instead of a circle that
  runs between pixels, the cursor outlines the exact pixel footprint of a
  press, snapped to the grid — the same coverage test the stroke rasterizes
  with, so what you see outlined is what lands. The eraser previews the same
  way, down to a single-pixel box at size 1, so the two line up when you are
  working pixel by pixel. Brushes past 256 px keep the round cursor, and the
  brush-cursor setting (Outline / Crosshair / Both / Hidden) still decides
  what is drawn.
- Switching layers while renaming one keeps the name. The edit box used to
  stay open on the old row with the typed name stranded in it; the name is now
  accepted and the box closes, on a row click or any other way the active
  layer changes. Esc still cancels.

## 0.19.0 — 2026-09-16

- Ctrl+drag duplicates as often as you like. The first Ctrl+drag lifted a copy
  of the selection, but every Ctrl+drag after that only moved the copy already
  in flight: it was captured by the transform box instead of stamping a new
  one. Ctrl+drag inside the box now drops the copy where it sits and lifts a
  fresh one from the selection it leaves behind. Ctrl on a handle still means
  Deform, and Ctrl+T keeps its own behavior.
- Moving or duplicating a selection is pixel-perfect again. Even a whole-pixel
  shift went through the resampler, where each output pixel averaged four
  bilinear taps — every move softened the pixels and feathered the edges, and
  it compounded on each repeat. A transform that only shifts the pixels by
  whole pixels now copies them verbatim.
- Delete drops the selection after clearing it, instead of leaving the
  marching ants around the hole. Both happen in one history step, so a single
  undo puts the pixels and the selection back. Preferences ▸ General ▸ "Delete
  also deselects" turns it off.

## 0.18.0 — 2026-09-16

- `C` selects the Move tool and `V` the Contour tool. Crop gives up `C` and
  ships unbound; `P`, which Contour used to hold, is free for it.
- Assigning a shortcut another action already holds now takes the key from
  that action and says so, instead of refusing the change. The old prompt
  offered Reassign / Keep both / Cancel and could read as the key simply not
  working.
- Shortcut equality ignored which spelling of Ctrl a chord carried, so a
  binding typed on the keyboard never compared equal to the same binding
  parsed from settings. Conflict detection and the "is this the default?"
  check both quietly missed because of it.
- Preferences stops reflowing while it is being used: the shortcut and chord
  buttons keep a fixed footprint as their text changes, every row's reset
  button is always drawn (disabled when there is nothing to undo) rather than
  appearing and disappearing, and the shortcut editor's messages sit on a
  reserved line instead of pushing the list down.

## 0.17.9 — 2026-09-16

- Only one mouse chord can be armed at a time. Clicking a second chord button
  left the first waiting for input too, so several rows sat on "Press a
  chord…" at once and it was anyone's guess which would take the next press.
- An armed chord button now takes the next mouse press wherever it lands,
  instead of only on the button. A chord you have to aim at the button is one
  you cannot bind when aiming is the thing that went wrong.
- Every row of Preferences ▸ Mouse has a Reset that puts that setting back to
  what it ships as, so a binding that stops working can be recovered without
  editing the settings file. Reset is greyed out when the value is already the
  default.

## 0.17.8 — 2026-09-16

- `Alt` picks a color again. Moving the pick chord to right-click left `Alt` +
  click bound to nothing, so the reflex every paint app shares stopped
  working and the status bar still advertised it. `Alt` now picks the
  foreground and `Alt` + right-click the background with any color tool,
  independent of the chords, and holding `Alt` shows the eyedropper. There is
  a toggle for it in Preferences ▸ Mouse.
- Binding a mouse chord is easier: right-click or middle-click a chord button
  to bind that button on its own, and once a button is armed a non-left press
  counts anywhere in the dialog instead of having to land on the button.
- The brush status-bar hint said right-click opened the brush settings, which
  has not been true since right-click became the color picker.

## 0.17.7 — 2026-09-16

- One cursor while picking a color. The system cursor stayed under the loupe
  alongside the precision crosshair, which showed as two pointers once the
  loupe shrank and moved up; it is hidden for as long as the loupe is up.
- The loupe sits closer to the pointer again, since it no longer needs the
  clearance its old size demanded.

## 0.17.6 — 2026-09-16

- Scaling past 10000% no longer fights itself. The width and height fields
  capped the box at 10000% and wrote that cap back on every frame, so a drag
  beyond it was undone as fast as it was made: the shape sat at the cap while
  its position kept sliding, which looked like jitter and drift. The fields
  now report only what the user types or drags into them, they ignore edits
  while a handle is being dragged, and they reach 100000%. A transform box is
  capped at 100000 pixels on a side, where the numbers stop meaning anything.

## 0.17.5 — 2026-09-16

- Thin selections transform predictably. On a selection only a few pixels
  across, the three handles along its short side pile up and a press meant
  for the corner used to land on the edge handle, scaling one axis only; a
  corner now wins over an edge handle it sits on. Corner scaling with the
  aspect ratio kept projects the pointer onto the box diagonal instead of
  taking the larger axis ratio, which let a hairline box jump to several
  hundred percent from a few pixels of drag across its thin side.
- Keep aspect is off by default for Free Transform and selection scaling;
  Shift holds the ratio while dragging a corner.

## 0.17.4 — 2026-09-16

- Transform handles stay reachable when the box is scaled past the window.
  Once a Free Transform or a selection grew beyond the visible canvas every
  handle sat off-screen, so a drag could only move the box and there was no
  way to scale it back or rotate it: the handles felt like they had stopped
  working. Handles that fall outside the view now park on its edge and drag
  the same edge or corner they always did. Nothing changes for a box that
  fits on screen.

## 0.17.3 — 2026-09-16

- The color picker loupe gained a precision crosshair on the pointer itself,
  so the pixel being sampled is marked on the canvas as well as shown in the
  magnifier. The loupe is about a third smaller, sits higher above the
  pointer, and its hex readout moved to the far side of the circle to keep the
  crosshair clear. An existing loupe size carries over to the new default
  unless it was resized by hand.

## 0.17.2 — 2026-09-16

- Right-click now picks a color on existing installs too. The new binding only
  reached fresh settings files, so an upgrade kept the old Alt+click pick chord
  and right-click went on opening the quick brush popup, doing nothing at all
  with the Rectangle and Ellipse tools since those no longer use a brush.
  Settings carry a schema number and migrate once on load; a pick chord you
  bound yourself is left alone.

## 0.17.1 — 2026-09-16

- The brush cursor follows the pointer while the quick brush settings popup is
  open, instead of staying pinned where the popup was opened, and it draws
  over the popup so a size or hardness change is visible even while the slider
  is under the pointer.

## 0.17.0 — 2026-09-16

- Pixel-perfect Rectangle and Ellipse tools. They paint hard pixels in the
  foreground color instead of stamping brush dabs, so edges are exact at any
  zoom and an ellipse is a clean pixel ellipse. The options bar gains an
  outline `Thickness` in pixels beside `Filled`, and the drag preview now
  traces the exact pixels that will be painted rather than a smooth vector
  shape. Shapes obey symmetry and the current selection as before. The Line
  tool still draws with the brush.
- Right-click picks a color. Holding it opens a round loupe of zoomed canvas
  pixels with the sampled pixel boxed at the center and its hex value below,
  so single pixels can be picked without zooming the view; the color updates
  as the pointer moves and lands on release. `Alt` + right-click picks the
  background color, the Eyedropper tool shows the same loupe, and the loupe's
  size and pixel count are in Preferences ▸ Canvas. Because a bare right-click
  is now a pick chord it takes that button from the quick brush settings
  popup, which is off by default as a result; both are rebindable in
  Preferences ▸ Mouse.
- The brush cursor previews size, hardness and roundness while the quick brush
  settings popup is open, instead of only after closing it. It is drawn at the
  point that opened the popup, stepping aside when the popup would cover it.

## 0.16.0 — 2026-09-16

- Aseprite-style selection editing. A selection now carries the eight
  transform handles: drag inside it to move the selected pixels (no Ctrl
  needed), drag a handle to scale, drag just outside the box to rotate.
  Ctrl+drag inside duplicates the selection into the current layer instead of
  moving it, leaving the original behind. Handles and the move/scale/rotate
  cursors show for the Move tool and every selection tool. A plain move no
  longer pops the Freeform/Deform/Warp panel over the canvas (Ctrl+T and
  pastes still show it), and pressing well clear of the box with a selection
  tool applies it and starts a new selection there. History records these as
  Move, Duplicate or Transform.

- Readable secondary text on any Custom theme color. Dim text (hidden layer
  names, history entries, panel tab titles, "Lock:", counts, hints) was a
  fixed gray, or egui's text faded halfway into the panel, which all but
  vanished on mid-tone chrome such as pink. It is now derived from the panel
  color with a guaranteed contrast, and every dim label uses it. Whether the
  Custom theme gets light or dark text is now decided by contrast too.

## 0.15.10 — 2026-09-14

- Layers panel scrolls to the active layer whenever it changes from
  elsewhere (Shift+W / Shift+S, undo, a canvas pick), so the highlighted row
  is always in view.

## 0.15.9 — 2026-09-14

- Chrome texture shows through list rows: the zebra stripes, hover and
  selection fills in the Layers, Brushes and History panels are translucent
  tints now instead of flat rectangles that punched holes in the texture.
- Chrome texture is visible on any theme color. The speckle pixels are now a
  lighter / darker version of the panel color rather than plain white and
  black at low alpha, which all but disappeared on mid-tone chrome such as
  a pink custom theme. Near-white chrome keeps a slightly fainter grain.

## 0.15.8 — 2026-09-14

- Exit safety net: right before the window closes, every document with
  unsaved changes is snapshotted to the crash-recovery folder, and so is any
  document whose `.qsk` on disk is missing or a different size from what is
  open, even when the app believes it is saved. The snapshots are offered
  under Recover Unsaved Work on the next start. This covers the "Confirm
  before closing unsaved work" preference being off as well.

## 0.15.7 — 2026-09-14

- Unsaved work is no longer mistaken for saved after a long session. Once the
  undo history reached its limit (200 steps) the "saved" marker compared
  equal to every later state, so the title lost its `*`, closing the window
  or the tab skipped the Unsaved Changes prompt, and crash-recovery snapshots
  stopped being written. The saved state is now tracked by a stable id that
  survives history trimming.

## 0.15.6 — 2026-09-14

- Free Transform / paste handles respond to the mouse and pen again while a
  tablet is in proximity. Tablet-sourced motion was only forwarded to paint
  sessions, so dragging a corner, rotating, deforming or moving floating
  pixels did nothing until the pointer left the tablet's range.

## 0.15.5 — 2026-09-12

- Undo/redo no longer switches the active layer: you stay on the layer you
  are on, unless that layer itself is removed by the undo.

## 0.15.4 — 2026-09-12

- Flash selected layer: when the active layer changes (Layers panel click,
  keyboard, undo), its pixels light up on the canvas for half a second and
  fade, so you can see which layer you just picked. Groups flash all their
  members. Off switch under Preferences ▸ Canvas ▸ "Flash selected layer".

- Pan inertia: a fast hand-tool drag (Space held, or middle-drag) keeps
  gliding briefly after release and eases to a stop instead of halting dead.
  Pausing before letting go, or any click, stops it. Off switch under
  Preferences ▸ Canvas ▸ "Pan inertia".

## 0.15.3 — 2026-09-11

- Pen barrel button mapped to right-click now right-clicks everywhere, not
  only on the canvas: the Layers, Brushes and Swatches context menus open
  with it. The remap happens before egui sees the input instead of inside the
  canvas.
- Pen eraser end: flipping the stylus temporarily switches to the Eraser and
  flips back when the tip returns, with any tool. On Windows the eraser is
  detected from the pointer messages directly, so it works without the
  octotablet backend and no longer depends on the driver reporting an
  inverted cursor at proximity time. Can be turned off under
  Preferences ▸ Tablet as before.
- Windows: new **WinTab** backend, on by default (Preferences ▸ Tablet ▸ "Use
  WinTab"), for Wacom tablets with "Use Windows Ink" turned off in the driver.
  Pressure, tilt, eraser end and barrel buttons come straight from the
  driver; previously the pen was a plain mouse without Ink. Falls back to the
  Windows Ink path when no driver is running. Toggling it takes effect after
  restart.

## 0.15.2 — 2026-09-11

- Quick move: hold `Ctrl` and drag with the left button to move the active
  layer (or the selected pixels, when there is a selection) with any tool,
  as the Move tool would; the Move cursor shows while the modifier is held.
  The chord is rebindable under Preferences ▸ Mouse (e.g. a Ctrl+middle or
  Alt+right drag), or can be cleared. Previously Ctrl+drag only moved with
  brush tools or from inside a selection.

## 0.15.1 — 2026-09-11

- Groups get Photoshop's **Pass Through** blend mode (the default for new
  groups): members blend directly with the layers below the group, so a
  Multiply layer inside a group still darkens what is underneath. Group
  opacity fades the members' effect. Pick Normal (or any other mode) to
  composite the members together first, as before.

## 0.15.0 — 2026-09-11

- Layer groups. Select several layers in the Layers panel (Ctrl+click adds
  one, Shift+click a range) and right-click ▸ **Group Selected** (`Ctrl+G`)
  folds them into a group; **Ungroup** (`Ctrl+Shift+G`) dissolves it. Groups
  nest, collapse with the caret, and carry their own opacity, blend mode,
  visibility, lock and clipping (members composite against each other
  first). Drag a layer onto the lower half of an open group to move it
  inside; drag groups as a whole. Duplicate, delete, move, merge (`Ctrl+E`
  on a group merges it into one layer) and the layer menus all understand
  groups, `.qsk` files keep them, and `.psd` export writes the members.
- Hue/Saturation (`Ctrl+H`, also `Ctrl+U`) is now a Photoshop-style dialog
  with live preview: Hue, Saturation and Lightness sliders (−100…100), a
  Colorize mode, and a Reset button. It applies only to the selected layers
  (a group stands for its members) and, when there is one, only inside the
  selection. Filters, Brightness/Contrast, Invert, Desaturate, Clear Layer
  and the layer flips likewise now apply to every selected layer.
- Layers panel: **Add Layer** at the top of the right-click menu, a group
  button in the footer, and lock/visibility of a group dims its members.

## 0.13.0 — 2026-09-11

- Free Transform (`Ctrl+T`, Edit menu): transforms the selected pixels, or
  the whole active layer when nothing is selected. Drag inside to move, the
  handles to scale (corners keep the aspect ratio, Shift frees it, Alt scales
  from the center), and outside the box to rotate (Shift snaps to 15°). A
  small panel beside the box picks the mode: **Freeform** (move / scale /
  rotate), **Resize** (move / scale only), **Rotate** (drag anywhere to spin
  about the center), **Deform** (drag the corners and edges freely,
  perspective-style; Ctrl+drag a handle in Freeform jumps straight there) and
  **Warp** (bend the pixels on a 2×2 to 6×6 control lattice). The options bar
  adds X, Y, W%, H% and angle fields, the aspect lock, Smooth/Pixel
  resampling and Reset. Enter, double-click or OK confirms; Esc or Cancel
  restores the layer. The selection follows the transformed pixels. Pasted
  images get the same transform box.
- Color panel shows either the HSV or the RGB sliders (Sliders dropdown),
  not both, so it takes up less space.
- Update check retries a dropped connection a few times before reporting
  an "Update problem".

## 0.12.6 — 2026-09-10

- Color picking is now a mouse chord that works with every tool that paints a
  color (brush, pencil, shapes, fill, gradient, text): Alt+click picks the
  foreground, Alt+right-click the background. Holding the chord's modifiers
  shows the eyedropper. Both chords are rebindable under Preferences ▸ Mouse
  (e.g. Ctrl+Shift+click or a bare right-click).

## 0.12.5 — 2026-09-10

- New default shortcuts: `R` selects the Rectangle tool, `Q` selects Rotate
  View, `Shift+W` / `Shift+S` select the layer above / below (wrapping
  around at the top and bottom of the stack).
- Ctrl+drag inside a selection moves the selected pixels with any tool; the
  pointer switches to the Move cursor while Ctrl is held over the selection.
- The Rotate View tool shows a rotate glyph as its cursor over the canvas.
- Tool options bar hides the brush settings for filled Rectangle/Ellipse
  shapes, which don't use them.
- The app version is shown at the right end of the status bar.
- Layers panel no longer overflows its dock tab: the blend/opacity header
  now fits the panel width and the layer list's scroll bar stays visible
  (the dock's own horizontal scroll area was pushing it off-screen).

## 0.12.4 — 2026-09-10

- Stylus barrel buttons mapped to right-click now work with Windows Ink on,
  with or without the dedicated tablet API setting, so pressure and
  right-click no longer have to be traded against each other. qsketch reads
  the pen button flags straight from the Windows pointer messages.

## 0.12.3 — 2026-09-10

- A stylus barrel button mapped to right-click in the tablet driver now
  works as a right-click in qsketch (quick brush popup, color pick, and so
  on) instead of starting a stroke. Requires "Use dedicated tablet API
  (Windows Ink)" in Settings → Tablet.

## 0.12.2 — 2026-09-10

- The hidden-layer eye icon is now much dimmer than the visible one on dark
  themes (and lighter on light themes), so the two states are easy to tell
  apart.
- Layer rows use a subtler alternating background.

## 0.12.1 — 2026-09-10

- Showing or hiding a layer no longer adds an undo step. Visibility is a
  view toggle: undo and redo leave it alone.
- The hidden-layer eye icon in the Layers panel is a darker grey so it
  stands out from the row.

## 0.12.0 — 2026-09-10

- qSketch now runs as a single instance. Opening a file from a file manager
  (or a second `qsketch file.qsk` launch) while it is already running opens
  the file in a new tab of the existing window and brings it to the front
  instead of starting another copy.
- Updating from inside the app now brings your work back: after the new
  build relaunches, every open file is reopened, and documents with unsaved
  changes (including untitled ones) are offered for recovery.

## 0.11.0 — 2026-09-10

- The update manifest URL is no longer built in. New installs start with
  update checks off until a URL is entered under Preferences ▸ General ▸
  Updates (Help ▸ Check for Updates… opens that page when none is set).
  Existing installs keep the URL they were updating from.
- Release tooling reads its key, update directory and URL from the
  environment or a gitignored `.env` instead of hard-coded paths.

## 0.10.1 — 2026-09-10

- New Document defaults its width and height to the image on the clipboard
  when there is one, like Photoshop.

## 0.10.0 — 2026-09-10

- Import brush tips from GIMP (`.gbr`, `.gih`) and Photoshop (`.abr`) brush
  files via the Brushes panel's Import button. Animated GIMP brushes and
  multi-brush ABR sets add one tip per brush.
- Open and save Photoshop `.psd` documents. Layer names, visibility, opacity,
  blend modes and clipping round-trip; 8- and 16-bit RGB and grayscale files
  open, and layer groups flatten into the layer list. Save keeps writing PSD
  for documents opened from one; Save As offers both formats.

## 0.9.3 — 2026-09-10

- Panel texture gains a Scale slider (0.25× to 4×) and a "Smooth filtering"
  checkbox; turn it off for crisp, aliased pixels when the tile is scaled.
- The Midnight theme is gone (too close to Graphite). Saved settings that
  used it open in Graphite.

## 0.9.2 — 2026-09-10

- Menu buttons now fill the whole title strip, so their hover highlight
  (not just the click) follows the pointer right up to the top edge.

## 0.9.1 — 2026-09-10

- Menus reach the top edge of the window: in a maximized window you can
  slam the pointer against the top of the screen and still click File,
  Edit, and the rest, just like the window buttons.
- Five more panel textures: Fading grid, Stars, Polka dots, Hearts, Argyle.
- Color panel no longer shows a scroll bar when everything fits: the picker
  now takes exactly the height left over after the sliders and recent
  colors, so a taller panel grows the picker and the whole panel stays
  visible.

## 0.9.0 — 2026-09-10

- Shortcut capture no longer binds a bare modifier press: holding Ctrl while
  choosing a chord such as Ctrl+F used to assign the shortcut to the Control
  key itself. Stored shortcuts on a bare modifier key are dropped on load.
- Duplicating the Background layer now yields a regular layer: the copy no
  longer inherits the implicit transparency lock, so the eraser reveals the
  layer beneath instead of painting the background color. Erasing on any
  layer with locked transparency shows a toast explaining why it paints.
- Layer right-click menu gains "Merge Visible" and "Flatten Image".
- Color panel fits any panel size: the picker fills the width, shrinks to a
  wide strip in a short panel, and the sliders stretch to the panel width.
- History panel no longer shows two scroll bars; its footer stays put.
- Panels and bars can carry a subtle texture: Brushed metal (default),
  Carbon weave, Paper, Fine grain, a Custom image tile, or None, with a
  strength slider and an optional top sheen (Preferences → Interface →
  Panel texture). Tiles are converted to neutral light/dark grain so they
  suit any theme.

## 0.8.1 — 2026-09-10

- Icon buttons (Tools strip, Layers/History/Swatches actions, eye/lock
  toggles, the tip button in the options bar) now light up on hover instead
  of looking greyed out.
- The Tools strip tab reads "Tools" again, next to its lock, and the strip is
  10% narrower.

## 0.8.0 — 2026-09-10

- **Compact window frame.** qSketch now draws its own title strip instead of
  the OS title bar: app icon, the File/Edit/… menus, the document title,
  an accent "Update" pill when a new version is ready, and
  minimize/maximize/close in one 24 px bar. Drag the empty part of the strip
  to move the window, double-click it to maximize, and resize from any
  window edge. Preferences › Interface › "Use system window frame" restores
  the OS decorations immediately.

## 0.7.2 — 2026-09-09

- Tool options bar simplified: the brush bar is now four groups (tool, tip,
  main knobs, and one dynamics group holding pressure, stabilizer, symmetry
  and More) instead of seven, and the accent-colored group edges and value
  bars are much fainter so the bar reads as one strip rather than a row of
  dividers.

## 0.7.1 — 2026-09-09

- Tools strip rearranging fixed: dragging no longer fights the panel's
  drag-to-scroll, tools are a uniform grid while unlocked or reordered (no
  group dividers), dropping on the left or right half of a tool places the
  dragged tool before or after it (accent insertion line shows where), and
  dropping on empty space moves it to the end.

## 0.7.0 — 2026-09-09

- **Custom theme.** Preferences › Interface has a sixth theme card, *Custom*,
  with a color picker for every slot (background, panels, widgets, border,
  text, accent, danger) and "Start from" buttons that copy a built-in theme.
  Edits apply live and are saved with your settings.
- **Icon sets.** New Preferences › Icons page with four sets: *Outline* (the
  default), *Filled*, *Classic* (more literal tool shapes) and *Classic
  Filled*. The filled sets switch every inline glyph in menus and panels too.
  An *Advanced* section lets you override any tool's icon with any of the
  1,500+ Phosphor glyphs via a searchable picker, with per-tool and global
  reset.
- **Rearrangeable Tools strip.** The Tools tab title is now a lock icon.
  Click it to unlock (it turns accent-colored), then drag tools to reorder
  them; click again to lock them in place. The order is saved; "Reset order"
  lives under Preferences › Interface. The Tools tab no longer has a close
  button (use Window › Tools to hide it).

## 0.6.1 — 2026-09-09

- Themes are monochromatic again: chips, panel tabs, the Tools strip and the
  status bar use one accent hue on neutral chrome instead of per-section
  colors.
- One-click updates: "Update and Restart" downloads, verifies, installs and
  relaunches without a second confirmation.

## 0.6.0 — 2026-09-09

- **Compact, color-coded chrome.** The menu bar, tool options bar and status
  bar are about half their previous height. Tool options are grouped into
  chips with a colored edge: blue for the tool's own settings, amber for
  brush/symmetry/stabilizer. Sliders became drag-values with a thin position
  bar (drag to change, click to type); Smoothing, Spacing, anti-aliasing and
  the stabilizer catch-up moved into a "More" menu. Dock panel tabs, the Tools
  strip group dividers, the active-tool ring and the status bar use the same
  section colors (blue tools, amber brush, pink color, green layers, purple
  view). "Compact tool options bar" is now "Minimal tool options bar".
- **Themes.** Preferences ▸ Interface offers five themes with preview cards:
  *Ink* (new default, indigo + pink from the app icon), *Graphite* (the
  previous dark look; existing "Dark" settings map to it), *Midnight* (OLED
  black), *Light* and *Sepia*.

## 0.5.0 — 2026-09-09

- **Symmetry painting.** Mirror Horizontal (`Shift+H`), Mirror Vertical
  (`Shift+V`) and radial symmetry (2–64 copies) apply to every brush-driven
  tool: Brush, Pencil, Eraser, Line, Rectangle, Ellipse and the Contour
  outline. Toggles live at the front of the options bar and under View ▸
  Symmetry; the center defaults to the canvas middle and can be placed with a
  click (crosshair button / "Set Symmetry Center…"), with guides drawn on the
  canvas. Each copy paints through its own stroke engine, so dynamics and
  scatter stay independent, and each stroke now gets a fresh random seed
  instead of repeating the same scatter pattern.
- **Stroke stabilizer.** Per-brush "Stabilizer" in the options bar: *Rope*
  (lazy brush: the stroke trails the pointer on a rope, so jitter shorter than
  the rope never lands; "Catch up" finishes at the pointer on release) and
  *Average* (moving window). Strength scales with zoom so it feels the same
  at any magnification. Saved with brush presets.
- **Crash recovery.** Every 2 minutes (Preferences ▸ General) unsaved
  documents are snapshotted to `<config>/autosave/` from a worker thread; on
  the next launch, snapshots left by a process that is no longer running are
  listed in a "Recover Unsaved Work" dialog (Recover / Discard per document or
  all). Recovered files keep their original path so Save writes back to it.
  Snapshots are deleted on save or a normal close.
- **Recent colors.** The Color panel keeps the last 20 colors painted with
  (brush, pencil, shapes, contour); click to use, right-click to set as
  background. Persisted across sessions.
- The tool options bar scrolls sideways (Shift+wheel) instead of clipping on
  narrow windows.

## 0.4.0 — 2026-09-09

- **Text tool** (`T`). Click the canvas to anchor text, type in the floating
  editor and watch it render live on the layer; Enter commits one "Text"
  history step, Shift+Enter breaks a line, Esc discards, and dragging the
  preview moves it. The options bar picks any installed font (plus egui's
  Ubuntu and Hack, and `.ttf`/`.otf` files dropped into `<config>/fonts/`),
  size, bold/italic (real faces when the family has them, synthesized
  otherwise), left/center/right alignment, line height, letter spacing and
  anti-aliasing (off for crisp pixel text). Core: `qsketch-core::text`
  (ab_glyph rasterizer), app: `fonts.rs` (fontdb discovery).
- **Contour tool** (`P`), Aseprite's filled freehand shape: drag a path, it
  closes on release and fills with the foreground color using the non-zero
  rule so self-crossing loops still fill; "Outline with brush" strokes the
  edge with the current brush in the same history step. A click is a dab.
- `Mask::from_polygon_rule` adds non-zero winding next to the even-odd lasso fill.

## 0.3.0 — 2026-09-09

- **Filter menu.** A new top-level menu between View and Window with 44
  image filters, grouped like Photoshop's: Blur (Gaussian, Box, Motion,
  Radial spin/zoom), Distort (Ripple, Wave, Twirl, Spherize, ZigZag, Polar
  Coordinates), Noise (Add Noise, Median, Dust & Scratches), Pixelate
  (Mosaic, Crystallize, Fragment, Color Halftone, Pointillize), Render
  (Clouds, Difference Clouds), Sharpen (Sharpen, Sharpen More, Unsharp
  Mask), Stylize (Find Edges, Emboss, Solarize, Diffuse, Oil Paint, Wind),
  Other (High Pass, Maximum, Minimum, Offset) and an Experimental group
  (Outline, Glow, Vignette, Pencil Sketch, Dither, Kaleidoscope, Chromatic
  Aberration, Scanlines, Pixel Sort, Glitch).
- Filter dialogs preview on the canvas while you drag; expensive filters
  wait for the slider release. Filters act on the active layer inside the
  selection, honor alpha lock, and work in premultiplied color so
  transparent edges never darken. `Ctrl+F` repeats the last filter,
  `Ctrl+Alt+F` reopens its dialog, and every filter is a remappable action.

## 0.2.4 — 2026-09-09

- **Navigator responds on press.** Pressing anywhere on the canvas preview
  centers the view there immediately, instead of waiting for a drag or a
  completed click; dragging continues to follow the pointer.

## 0.2.3 — 2026-09-09

- **Menu bar switches menus on hover.** With one menu open, moving the
  pointer over another title now opens that one (egui's built-in menu bar
  only switched on click, so the old dropdown stayed open).

## 0.2.2 — 2026-09-08

- **Fixed the brush tip angle painting mirrored.** The dial, cursor and
  preview showed the angle counter-clockwise but strokes were rotated
  clockwise; the engine now matches the dial.

## 0.2.1 — 2026-09-08

- **Fixed the Windows self-update never running the installer.** The
  `cmd /C start ... && start ...` script was passed with escaped quotes, so
  cmd tried to run `\\` ("Windows cannot find '\\'") and qSketch had already
  exited. Installs from 0.1.0/0.2.0 need this version installed by hand once.

## 0.2.0 — 2026-09-08

- **Brush customization.** New **Brush Settings** panel (**F9**, Window menu,
  the sliders button in the options bar, or double-click a preset) modeled on
  Photoshop's Brush panel: **Brush Tip Shape** (tip picker, size, flip X/Y,
  angle + roundness dial, hardness, spacing), **Shape Dynamics** (size /
  angle / roundness jitter, angle follows stroke direction or pressure,
  minimum diameter/roundness), **Scattering** (distance, both axes, count,
  pressure control), **Texture** (tiled paper grain with scale, depth,
  invert, Multiply / Subtract / Height modes, per-tip or canvas-locked),
  **Transfer** (flow jitter), **Color Dynamics** (foreground/background,
  hue, saturation, brightness jitter per dab) and **Noise**. Every section
  has an on/off box like Photoshop, values are kept while off, and a live
  stroke preview at the bottom re-renders with the real engine.
- **Custom tips and textures.** Ten procedural tips (Chalk, Charcoal,
  Spatter, Splotch, Scratchy, Bristle, Square, Star, Leaf, Flat Marker) and
  eight grain textures ship built in. Import any PNG/JPEG as a tip (dark =
  paint) or texture (light = paint), or define one from the current
  selection; user files live in `<config>/brush_tips/` and
  `<config>/textures/` and reload on start. New presets: Chalk, Charcoal,
  Spatter, Scatter Leaves, Flat Marker, Dry Bristle (existing installs: use
  the Brushes panel's restore button to see them).
- Brush preset rows now show a real rendered stroke; the canvas cursor
  follows the tip's angle and roundness; hardness hides for image tips.

- **In-app self-update.** qSketch checks a signed manifest
  (`qsketch-latest.json`) on startup (every 6 h, configurable) and via
  Help ▸ Check for Updates…, downloads the release for this platform, verifies
  its minisign signature, then installs and relaunches (Windows: silent NSIS
  installer; Linux: replaces the running executable from the tarball). Skip,
  Later, interval and manifest URL live in Preferences ▸ General ▸ Updates.
  `scripts/release.sh <version> "<notes>"` builds, signs and publishes a release.
- **Paste is now a floating placement.** Ctrl+V pastes onto the active layer
  as a floating image with handles: drag to move, drag handles to scale
  (corners keep aspect; Shift toggles), Enter/double-click applies, Esc or
  Undo discards, arrow keys nudge. Images larger than the document are
  shrunk to fit; Paste in Place keeps the original position. The paste is
  recorded as a "Paste" history step.
- **Fixed keyboard copy/cut/paste never firing.** `egui-winit` swallows the
  Ctrl+C/X/V key presses (and emits nothing for an image-only clipboard); the
  app now listens for the clipboard events and falls back to the key release.
- **Selection-aware rotate/flip.** Rotate 90° CW (**Ctrl+R**), CCW, 180° and
  Flip Horizontal (**Shift+X**) / Vertical act on the floating paste, else the
  selected pixels (in place, selection follows), else the whole canvas.
- **Rectangular Marquee is on G** (M still works); Paint Bucket moved to F.
  Export Image moved to Ctrl+Alt+Shift+S (it clashed with Merge Visible).
- **Middle-button drag pans** with any tool.
- **Right-click opens quick brush settings** (size, hardness, opacity, flow,
  smoothing, presets) for brush-based tools.
- **Alt+click picks the foreground color** and Alt+right-click the background
  with brush-based tools (previously Alt+click always set the background).
- New **Preferences ▸ Mouse** page to toggle each of the mouse behaviors above.
- The tool options bar has a fixed height and no longer jumps when a
  temporary tool (Space, Alt) is active.

## 0.1.0 — initial release

The first public release of qSketch: a fast, professional sketching and
raster painting desktop app built in Rust on `egui`/`wgpu`.

- **Raster engine.** Tiled (64x64), copy-on-write RGBA8 layer storage so undo
  snapshots and document cloning are cheap; straight-alpha layer storage with
  a premultiplied GPU compositor.
- **Brush engine.** Photoshop-style flow/opacity semantics with a per-stroke
  coverage buffer, pressure-to-size and pressure-to-opacity curves,
  configurable hardness/spacing/smoothing, and seven presets (Hard Round,
  Soft Round, Pencil, Ink Pen, Airbrush, Marker, Pixel).
- **Layers.** Opacity, 20 blend modes, alpha lock, clipping masks, visibility/
  lock toggles, reordering, duplicate, merge down, merge visible, and
  flatten.
- **Selections.** Rectangle, ellipse, lasso and magic-wand tools with add/
  subtract/intersect modifiers, anti-aliased coverage, marching-ants outline
  rendering, and move/lift/drop of floating selections.
- **Tools.** Move, rectangular/elliptical marquee, lasso, magic wand, crop,
  eyedropper, brush, pencil, eraser, paint bucket, gradient, line, rectangle,
  ellipse, zoom, hand and rotate-view.
- **Image and layer operations.** Canvas resize (9-point anchor), image
  resize (nearest/bilinear), crop, flip/rotate (canvas and per-layer), fill,
  gradient fill, invert, desaturate, brightness/contrast, hue/saturation.
- **Undo history.** A linear, jumpable history list (Photoshop-style History
  panel) backed by cheap document snapshots, with a configurable retention
  limit.
- **GPU-accelerated canvas.** A `wgpu` renderer that re-uploads only dirty
  64x64 tiles per frame, pan/zoom/rotate/flip view controls, a checkerboard
  background, and an optional pixel grid at high zoom.
- **Tablet input.** Native pen/touch pressure out of the box, plus an
  optional `octotablet` backend (Windows Ink RealTimeStylus / Wayland
  tablet-v2) for tilt and eraser-tip detection.
- **Dockable UI.** A drag/split/float workspace (`egui_dock`) with Tools,
  Layers, History, Color, Swatches, Navigator, Brushes and Info panels; the
  layout persists between sessions.
- **Fully remappable keyboard shortcuts** via Edit ▸ Preferences ▸ Keyboard
  Shortcuts, with conflict detection and per-user overrides.
- **Native `.qsk` file format.** A ZIP container of straight-alpha layer
  PNGs plus a JSON manifest, an optional selection mask and a flattened
  preview — inspectable and recoverable with ordinary tools.
- **Import/export.** PNG, JPEG, BMP, TGA, WebP, GIF and TIFF via the `image`
  crate, in addition to native `.qsk`.
- **Cross-platform packaging.** A Windows NSIS installer and portable ZIP,
  and a Linux tarball with a freedesktop.org `.desktop` entry and icons.
