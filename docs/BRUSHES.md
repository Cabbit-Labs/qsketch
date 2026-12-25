# Brushes for wear, rust and stone

Nine of the built-in brushes, five of the tips and eight of the grain textures are for painting textures: rusted steel, old paint, dirt and
rock. They came out of painting the wrecks and boulders of a game's wasteland, and are in the app (Brushes panel, `F5`) and in the MCP
server's `stroke` tool under the same names. Sizes below are for a texture of about 400 pixels to the meter; scale them with yours.

A brush list saved by an older version gets the new brushes added at the next start. If you deleted one and want it back: Brushes panel,
**Restore default presets** (this replaces the whole list).

## The brushes

| Brush | What it lays | How to use it |
|---|---|---|
| **Rust Bloom** | Patches with wandering rims and islands, scaly inside | Short strokes or single dabs, 20 to 80 px. Three coats at the same seed make it real: a dark oxide brown at full size, the rust color a little smaller, a near-black heart at half |
| **Flaked Paint** | Paint that has come off in plates, hairlines at the breaks | Long, wide strokes in the paint's color over bare metal, primer or wood. In `erase` mode it takes the *held* paint instead |
| **Paint Chips** | Loose angular flakes | Along an edge or under a peeling patch; primer or bare metal color |
| **Grime Wash** | Dirt with no outline, building up slowly | Many crossing strokes on a `multiply` layer, 100 px and up, a warm brown. Heaviest in corners and low down |
| **Rain Streaks** | Runs down a wall, of every length | Drag *across* the wall, or down it, under a sill or a bolt row. The streaks stand still on the canvas, so passes join up. Always vertical: turn the layer for a slope |
| **Stone Grain** | Swells, worn cracks and pits of old rock | Cover the whole face: a dark pass at 0.4 to 0.6 opacity, then a light pass at another Texture Scale (`texture_scale` in the MCP server) |
| **Strata** | Level beds with fine laminae | Cover a cliff or boulder face, darker than the ground, then a second time lighter at half the opacity. Beds run along x |
| **Stone Pits** | Pits of every size | Scattered dabs in a dark tone, then again one or two pixels up and left in a light one: they become holes |
| **Lichen** | Rosettes, crusted at the rim, broken in the middle | Sparse dabs on the sides that stay damp; a pale gray-green, an ochre and a rust orange, few of each |

## The tips and grains they are made of

Tips, under **Wear and Weather**: `Corroded Patch`, `Paint Chips`, `Stone Pits`, `Lichen Rosette`, `Grime Cloud`.

Grains (light is where paint passes), all seamless:

- **Wear**: `Rust Scale` (rust close to), `Corrosion` (hard black and white, white where rust came through), `Flaked Paint` (white is the paint
  still held), `Rain Streaks` (vertical), `Lichen`.
- **Stone & Earth**: `Sandstone Beds` (level beds), `Weathered Rock`, `Caked Dust`.

Any brush can take any of them in Brush Settings (`F9`), or by `texture`, `texture_scale`, `texture_depth` and `texture_invert` in the MCP
server's `stroke`. `Corrosion`, `Flaked Paint` and `Lichen` want Depth 1 and the Multiply mode; the
others work from Depth 0.3 up.

## Rust by a mask (MCP)

For a whole sheet of corrosion that every coat follows exactly, cut slow clouds at a level and use them as a mask:

1. `add_layer` "field", `apply_filter` `clouds` black to white, `scale` 40 (small blooms) to 200 (sheets), a `seed`.
2. To gather it at an edge, lay a white gradient to see-through over the field on a layer of its own and `merge_down`.
3. `apply_filter` `levels` with `rgb: {in_black: t - 4, in_white: t + 4}`; `t` about 200 is a few spots, 150 is half gone.
4. `add_layer` for the coat, `fill` it, `mask` `action: add, from: lightness, source: "field"`, then delete the field.
5. Again with the same seed and a higher `t` for the next coat in: stain (t - 9), oxide (t - 3), rust (t), dark rust (t + 26), pitted
   heart (t + 52).

## Adding one

A tip is a function in `crates/qsketch-core/src/tip/tips.rs`, a grain one in `tip/textures.rs`; a line in that file's `SPECS` names it and
files it in a group. A brush is an entry in `BrushSettings::presets` (`brush.rs`); the app and the MCP server both list what is there. Names
are kept for good, since brushes refer to tips and grains by them. A brush added later reaches people's saved lists by a step in
`Settings::migrate`. To look at them: `QSKETCH_TIP_SHEET=<dir> cargo test -p qsketch-core tip_contact_sheets -- --ignored`.
