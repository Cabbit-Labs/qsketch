use std::collections::BTreeSet;
use std::path::Path;

use qsketch_core::io::image_io;
use qsketch_core::{Raster, Rgba8};
use serde_json::{json, Value};

use super::*;

mod looks;
mod scatter;
mod seamless;
mod stroke;

fn ok(s: &mut Session, name: &str, arguments: Value) -> Reply {
    s.call(name, &arguments).unwrap_or_else(|e| panic!("{name}: {e:#}"))
}

/// The tool must fail, leave the document and its history as they were, and say why.
fn err(s: &mut Session, name: &str, arguments: Value) -> String {
    let (before, steps) = (print(s), s.doc.history.len());
    let said = match s.call(name, &arguments) {
        Ok(r) => panic!("{name} {arguments} should have failed: {}", r.text),
        Err(e) => format!("{e:#}"),
    };
    assert_eq!(print(s), before, "{name} {arguments} failed and changed the document");
    assert_eq!(s.doc.history.len(), steps, "{name} {arguments} failed and took a step");
    said
}

/// Everything about the document that a tool can change, to compare.
fn print(s: &Session) -> String {
    let d = s.state();
    let mut out = format!("{}x{} {:?} {} {:?}", d.width, d.height, d.palette, d.palette_lock, d.tags);
    out += &format!("{} {} {:?}", d.active, d.frame, d.selection.as_ref().map(|m| m.data().to_vec()));
    for l in &d.layers {
        out += &format!("{:?}{:?}", l.props, l.raster.to_rgba());
        out += &format!("{:?}", l.mask.as_ref().map(|m| m.data().to_vec()));
        for c in &l.cels {
            out += &format!("{:?}{:?}", c.link, c.image.to_rgba());
        }
    }
    out + &format!("{:?}", d.frames)
}

fn start(w: u32, h: u32) -> Session {
    let mut s = Session::default();
    ok(&mut s, "new_document", json!({"size": [w, h], "palette": ["#000000", "#ff0000", "#00ff00", "#0000ff"]}));
    s
}

/// What `read_pixels` answers for a region, as rows.
fn rows(s: &mut Session, more: Value) -> Vec<String> {
    let text = ok(s, "read_pixels", more).text;
    text.lines().skip(1).filter(|l| !l.starts_with("key:")).map(str::to_string).collect()
}

fn px(s: &Session, layer: &str, x: i32, y: i32) -> Rgba8 {
    s.state().layers.iter().find(|l| l.name() == layer).unwrap().raster.get_pixel(x, y)
}

fn picture(reply: &Reply) -> Raster {
    image_io::decode_bytes(&reply.images[0]).unwrap()
}

fn ask(s: &mut Session, id: u32, method: &str, params: Value) -> Value {
    handle(s, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).unwrap()
}

#[test]
fn the_protocol_answers_a_client_and_every_tool_has_a_sound_schema() {
    let mut s = Session::default();
    let hello = ask(&mut s, 1, "initialize", json!({"protocolVersion": "2025-03-26"}));
    assert_eq!(hello["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(hello["result"]["serverInfo"]["name"], "qsketch");
    assert!(hello["result"]["instructions"].as_str().unwrap().contains("render"));
    // a version it does not know: its own newest
    let other = ask(&mut s, 2, "initialize", json!({"protocolVersion": "1999-01-01"}));
    assert_eq!(other["result"]["protocolVersion"], VERSIONS[0]);
    assert!(handle(&mut s, &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    assert_eq!(ask(&mut s, 3, "ping", json!({}))["result"], json!({}));
    assert_eq!(ask(&mut s, 4, "nonsense", json!({}))["error"]["code"], -32601);
    let list = ask(&mut s, 5, "tools/list", json!({}));
    let mut names = BTreeSet::new();
    for t in list["result"]["tools"].as_array().unwrap() {
        let (name, schema) = (t["name"].as_str().unwrap(), &t["inputSchema"]);
        assert!(names.insert(name.to_string()), "{name} is there twice");
        assert!(t["description"].as_str().unwrap().len() > 40, "{name} says what it is for");
        assert_eq!(schema["type"], "object");
        for need in schema["required"].as_array().unwrap() {
            assert!(schema["properties"].get(need.as_str().unwrap()).is_some(), "{name} has no {need}");
        }
        for (key, p) in schema["properties"].as_object().unwrap() {
            assert!(p.get("description").is_some(), "{name}.{key} is not described");
        }
    }
    // every tool the guide names in code is there, and every tool is in this list
    assert_eq!(names.len(), tools::TOOLS.len());
    for word in ["draw_pixels", "render", "save_document", "export", "set_palette", "batch"] {
        assert!(names.contains(word) && GUIDE.contains(word));
    }
    // a call's answer: words, a picture; and a failure is an answer too
    let call = json!({"name": "render", "arguments": {}});
    let call = ask(&mut s, 6, "tools/call", call);
    assert_eq!(call["result"]["isError"], false);
    assert_eq!(call["result"]["content"][1]["mimeType"], "image/png");
    let bad = ask(&mut s, 7, "tools/call", json!({"name": "draw_shape", "arguments": {"shape": "blob"}}));
    assert_eq!(bad["result"]["isError"], true);
    assert!(bad["result"]["content"][0]["text"].as_str().unwrap().contains("ellipse"));
}

#[test]
fn it_serves_a_line_a_message() {
    let mut out = Vec::new();
    let lines = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\nnot json\n[{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}]\n";
    serve(&lines[..], &mut out).unwrap();
    let said: Vec<Value> =
        std::str::from_utf8(&out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(said.len(), 3);
    assert_eq!(said[1]["error"]["code"], -32700);
    assert_eq!(said[2][0]["id"], 2);
}

#[test]
fn a_wrong_call_says_what_would_be_right_and_changes_nothing() {
    let mut s = start(8, 8);
    ok(&mut s, "draw_pixels", json!({"rows": ["ab"]}));
    assert!(err(&mut s, "draw_pixels", json!({"row": ["ab"]})).contains("did you mean \"rows\""));
    assert!(err(&mut s, "nonsense", json!({})).contains("draw_pixels"));
    assert!(err(&mut s, "draw_pixels", json!({"rows": ["ab", "az"]})).contains("row 1 has 'z' at column 1"));
    assert!(err(&mut s, "draw_pixels", json!({"pixels": [[1, 1]]})).contains("color"));
    assert!(err(&mut s, "draw_pixels", json!({"pixels": [[1.5, 1]], "color": "a"})).contains("[x, y]"));
    assert!(err(&mut s, "draw_pixels", json!({"rows": ["a"], "at": [20, 20]})).contains("8 x 8"));
    assert!(err(&mut s, "draw_pixels", json!({"rows": ["a"], "layers": "ink"})).contains("\"Layer 1\""));
    assert!(err(&mut s, "draw_pixels", json!({"rows": ["a"], "frame": 2})).contains("1 frame"));
    assert!(err(&mut s, "fill", json!({"color": "octarine"})).contains("#rrggbb"));
    assert!(err(&mut s, "fill", json!({"color": "#+1+1+1"})).contains("not a color"));
    assert!(err(&mut s, "fill", json!({"color": 9})).contains("4 colors"));
    assert!(
        err(&mut s, "draw_shape", json!({"shape": "line", "points": [[0, 0], [3, 3]], "fill": "a"})).contains("inside")
    );
    assert!(
        err(&mut s, "draw_shape", json!({"shape": "rect", "rect": [0, 0, 0, 4], "fill": "a"})).contains("1 or more")
    );
    assert!(err(&mut s, "draw_shape", json!({"shape": "line", "points": [[0, 0], [2000000000, 3]], "line": "a"}))
        .contains("points"));
    // (a batch that fails half way: the first call is undone with it, the palette's lock too)
    let half = json!({"calls": [
        {"tool": "set_palette", "arguments": {"locked": true}},
        {"tool": "fill", "arguments": {"color": "b"}},
        {"tool": "canvas", "arguments": {"action": "resize", "size": [64, 64]}},
        {"tool": "fill", "arguments": {"color": "b", "at": [99, 0]}},
    ]});
    assert!(err(&mut s, "batch", half).contains("call 4 of 4"));
    assert!(err(&mut s, "batch", json!({"calls": [{"tool": "export", "arguments": {}}]})).contains("by itself"));
    // a new document is not started over work that is not saved
    assert!(err(&mut s, "new_document", json!({"size": [4, 4]})).contains("discard"));
    assert!(err(&mut s, "new_document", json!({"size": [0, 4], "discard": true})).contains("16384"));
    ok(&mut s, "new_document", json!({"size": [4, 4], "discard": true}));
}

#[test]
fn pixels_are_drawn_by_letters_and_by_place_and_read_back_the_same() {
    let mut s = start(8, 4);
    let block = json!(["..bb", ".b#b", "bbbb"]);
    let said = ok(&mut s, "draw_pixels", json!({"rows": block, "key": {"#": "#12345680"}, "at": [1, 1]})).text;
    assert!(said.contains("Drew 9 pixels in 2 colors") && said.contains("x 1 to 4, y 1 to 3"), "{said}");
    assert_eq!(px(&s, "Layer 1", 3, 2), Rgba8::new(0x12, 0x34, 0x56, 0x80));
    // what is read back draws the same picture
    let text = ok(&mut s, "read_pixels", json!({})).text;
    let key: Value = serde_json::from_str(text.lines().last().unwrap().strip_prefix("key: ").unwrap()).unwrap();
    let was = s.state().layers[0].raster.to_rgba();
    let again = rows(&mut s, json!({}));
    ok(&mut s, "fill", json!({"color": "transparent"}));
    assert!(s.state().layers[0].raster.is_empty());
    ok(&mut s, "draw_pixels", json!({"rows": again, "key": key, "at": [1, 1]}));
    assert_eq!(s.state().layers[0].raster.to_rgba(), was);
    // '_' clears, '.' leaves
    ok(&mut s, "draw_pixels", json!({"rows": ["._"], "at": [3, 1]}));
    assert_eq!(rows(&mut s, json!({"region": [0, 1, 8, 1]})), ["...b...."]);
    // by place, mirrored, some of it off the canvas
    let said =
        ok(&mut s, "draw_pixels", json!({"pixels": [[0, 0], [1, 0, "c"], [-1, 0]], "color": "d", "mirror": "x"})).text;
    assert!(said.contains("1 pixel of them fell outside"), "{said}");
    assert_eq!(rows(&mut s, json!({"region": [0, 0, 8, 1]})), ["dc....cd"]);
}

#[test]
fn shapes_have_hard_edges_and_both_their_ends() {
    let mut s = start(12, 8);
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [1, 1, 5, 4], "line": "a", "fill": "b"}));
    assert_eq!(rows(&mut s, json!({})), ["aaaaa", "abbba", "abbba", "aaaaa"]);
    ok(&mut s, "draw_shape", json!({"shape": "line", "points": [[8, 0], [11, 3]], "line": "c"}));
    assert_eq!(rows(&mut s, json!({"region": [8, 0, 4, 4]})), ["c...", ".c..", "..c.", "...c"]);
    ok(&mut s, "fill", json!({"color": "transparent"}));
    ok(&mut s, "draw_shape", json!({"shape": "ellipse", "rect": [0, 0, 6, 6], "fill": "d"}));
    assert_eq!(rows(&mut s, json!({})), [".dddd.", "dddddd", "dddddd", "dddddd", "dddddd", ".dddd."]);
    ok(&mut s, "fill", json!({"color": "transparent"}));
    ok(&mut s, "draw_shape", json!({"shape": "polygon", "points": [[2, 0], [4, 2], [0, 2]], "fill": "b", "line": "a"}));
    assert_eq!(rows(&mut s, json!({})), ["..a..", ".aba.", "aaaaa"]);
    ok(&mut s, "draw_shape", json!({"shape": "polyline", "points": [[0, 5], [2, 5], [2, 7]], "line": "c"}));
    assert_eq!(rows(&mut s, json!({"region": [0, 5, 3, 3]})), ["ccc", "..c", "..c"]);
}

#[test]
fn a_fill_spreads_over_a_color_a_selection_or_a_layer() {
    let mut s = start(6, 3);
    ok(&mut s, "draw_shape", json!({"shape": "line", "points": [[2, 0], [2, 2]], "line": "a"}));
    ok(&mut s, "fill", json!({"color": "b", "at": [0, 0]}));
    assert_eq!(rows(&mut s, json!({"region": [0, 0, 6, 1]})), ["bba..."]);
    ok(&mut s, "history", json!({"action": "undo"}));
    ok(&mut s, "fill", json!({"color": "b", "at": [0, 0], "contiguous": false}));
    assert_eq!(rows(&mut s, json!({"region": [0, 0, 6, 1]})), ["bbabbb"]);
    // by what all layers show together: the empty layer above is filled round the line below it
    ok(&mut s, "add_layer", json!({"name": "over"}));
    ok(&mut s, "fill", json!({"color": "c", "at": [5, 0], "sample": "all"}));
    assert_eq!(rows(&mut s, json!({"region": [0, 0, 6, 1]})), ["...ccc"]);
    ok(&mut s, "select", json!({"what": "rect", "rect": [0, 0, 2, 1]}));
    ok(&mut s, "fill", json!({"color": "d"}));
    assert_eq!(rows(&mut s, json!({"region": [0, 0, 6, 2]})), ["dd.ccc", "...ccc"]);
    ok(&mut s, "select", json!({"what": "none"}));
    let g = json!({"from": [0, 0], "to": [5, 0], "colors": ["#000000", "#ffffff"]});
    ok(&mut s, "fill", json!({ "gradient": g }));
    assert_eq!((px(&s, "over", 0, 1), px(&s, "over", 5, 1)), (Rgba8::BLACK, Rgba8::WHITE));
    assert!(
        err(&mut s, "fill", json!({"gradient": {"from": [0, 0], "to": [1, 0], "colors": ["a"]}})).contains("2 to 8")
    );
    assert!(err(&mut s, "fill", json!({"gradient": {"form": [0, 0]}})).contains("\"from\""));
}

#[test]
fn layers_are_added_set_moved_grouped_and_merged() {
    let mut s = start(4, 4);
    ok(&mut s, "add_layer", json!({"name": "ink", "opacity": 0.5, "blend": "Multiply"}));
    let twin = ok(&mut s, "add_layer", json!({"name": "ink"})).text;
    assert!(twin.contains("\"ink 2\"") && twin.contains("Note:"), "{twin}");
    let names = |s: &Session| s.state().layers.iter().map(|l| l.name().to_string()).collect::<Vec<_>>();
    assert_eq!(names(&s), ["Layer 1", "ink", "ink 2"]);
    ok(&mut s, "arrange_layers", json!({"action": "move", "layers": "ink 2", "below": "Layer 1"}));
    assert_eq!(names(&s), ["ink 2", "Layer 1", "ink"]);
    ok(&mut s, "set_layer", json!({"layers": "ink*", "visible": false, "notes": "later"}));
    assert_eq!(s.state().layers.iter().filter(|l| !l.visible()).count(), 2);
    // (a hidden layer can be drawn on, and it says so)
    assert!(ok(&mut s, "draw_pixels", json!({"rows": ["a"], "layers": "ink"})).text.contains("hidden"));
    ok(&mut s, "arrange_layers", json!({"action": "group", "layers": ["ink", "Layer 1"], "name": "all"}));
    assert_eq!(names(&s), ["ink 2", "Layer 1", "ink", "all"]);
    ok(&mut s, "arrange_layers", json!({"action": "move", "layers": "ink 2", "into": "all"}));
    assert_eq!(s.state().members(3).len(), 3);
    assert!(
        err(&mut s, "arrange_layers", json!({"action": "move", "layers": "all", "above": "ink"})).contains("itself")
    );
    assert!(err(&mut s, "arrange_layers", json!({"action": "move", "layers": "ink"})).contains("above"));
    assert!(err(&mut s, "draw_pixels", json!({"rows": ["a"], "layers": "all"})).contains("group"));
    assert!(err(&mut s, "set_layer", json!({"layers": "ink", "blend": "pass through"})).contains("group"));
    assert!(err(&mut s, "set_layer", json!({"layers": "ink", "blend": "loud"})).contains("soft light"));
    assert!(err(&mut s, "set_layer", json!({"layers": "ink", "opacity": 50})).contains("0 to 1"));
    assert!(err(&mut s, "set_layer", json!({"layers": "ink"})).contains("opacity"));
    ok(&mut s, "arrange_layers", json!({"action": "ungroup", "layers": "all"}));
    // locks
    ok(&mut s, "set_layer", json!({"layers": "ink", "locked": true}));
    assert!(err(&mut s, "fill", json!({"layers": "ink", "color": "a"})).contains("\"locked\": false"));
    assert!(err(&mut s, "arrange_layers", json!({"action": "delete", "layers": "ink"})).contains("locked"));
    ok(&mut s, "set_layer", json!({"layers": "ink", "locked": false, "alpha_locked": true, "visible": true}));
    ok(&mut s, "fill", json!({"layers": "ink", "color": "b"}));
    assert_eq!(rows(&mut s, json!({"layer": "ink", "region": [0, 0, 4, 1]})), ["b..."], "only where there was a pixel");
    assert!(err(&mut s, "fill", json!({"layers": "ink", "color": "transparent"})).contains("alpha_locked"));
    // copies, and one layer of them all
    ok(&mut s, "arrange_layers", json!({"action": "duplicate", "layers": "ink", "name": "copy"}));
    ok(&mut s, "arrange_layers", json!({"action": "merge_down", "layers": "copy"}));
    assert!(err(&mut s, "arrange_layers", json!({"action": "delete", "layers": "*"})).contains("one layer"));
    ok(&mut s, "arrange_layers", json!({"action": "flatten"}));
    assert_eq!(s.state().layers.len(), 1);
    assert!(err(&mut s, "arrange_layers", json!({"action": "rasterize"})).contains("already"));
    // which layer is active is not an edit
    let steps = s.doc.history.len();
    ok(&mut s, "set_layer", json!({"layers": "Background", "active": true}));
    assert_eq!(s.doc.history.len(), steps);
}

#[test]
fn a_merge_keeps_every_frame() {
    let mut s = start(3, 1);
    ok(&mut s, "add_layer", json!({"name": "top"}));
    ok(&mut s, "frames", json!({"action": "add", "count": 2, "copy": false}));
    for (f, layer, row) in [(1, "Layer 1", "a.."), (2, "Layer 1", ".a."), (1, "top", ".b."), (3, "top", "..b")] {
        ok(&mut s, "draw_pixels", json!({"rows": [row], "layers": layer, "frame": f}));
    }
    for how in ["merge_down", "merge_visible", "flatten"] {
        ok(&mut s, "arrange_layers", json!({"action": how, "layers": "top"}));
        assert_eq!(s.state().layers.len(), 1);
        for (f, row) in [(1, "ab."), (2, ".a."), (3, "..b")] {
            assert_eq!(rows(&mut s, json!({"frame": f, "region": [0, 0, 3, 1]})), [row], "{how}, frame {f}");
        }
        ok(&mut s, "history", json!({"action": "undo"}));
    }
}

#[test]
fn a_palette_is_made_changed_and_kept_to() {
    let mut s = start(3, 1);
    ok(&mut s, "draw_pixels", json!({"rows": ["abb"]}));
    ok(&mut s, "add_layer", json!({"name": "two"}));
    ok(&mut s, "draw_pixels", json!({"rows": ["..b"]}));
    ok(&mut s, "frames", json!({"action": "add"}));
    // a swap reaches every layer and frame
    let said = ok(&mut s, "set_palette", json!({"set": {"b": "#aa00aa"}, "recolor": true})).text;
    assert!(said.contains("b = #aa00aa (index 1, 2 pixels here)"), "{said}");
    for (layer, f) in [("Layer 1", 1), ("Layer 1", 2), ("two", 1), ("two", 2)] {
        assert_eq!(rows(&mut s, json!({"layer": layer, "frame": f, "region": [2, 0, 1, 1]})), ["b"]);
    }
    // added, ramped, taken out, sorted
    ok(&mut s, "set_palette", json!({"add": ["#ffffff"], "ramp": ["#000000", "#808080", 3]}));
    assert_eq!(s.state().palette.len(), 7);
    ok(&mut s, "set_palette", json!({"remove": ["#ffffff", "c"], "sort": "light"}));
    assert_eq!(s.state().palette.len(), 5);
    // locked: what is drawn is one of its colors, and it says so
    ok(&mut s, "set_palette", json!({"palette": "game boy", "locked": true}));
    let said = ok(&mut s, "fill", json!({"color": "#a0c010"})).text;
    assert!(said.contains("the palette is locked") && said.contains("#9bbc0f"), "{said}");
    ok(&mut s, "fill", json!({"gradient": {"from": [0, 0], "to": [2, 0], "colors": ["#000000", "#ffffff"]}}));
    let drawn = s.state().active_layer().raster.get_pixel(1, 0);
    assert!(s.state().palette.index_of(drawn).is_some(), "a gradient too: {drawn:?}");
    // (an added color is its own, not the nearest there is)
    ok(&mut s, "set_palette", json!({"add": ["#123456"]}));
    assert_eq!(s.state().palette.colors[4], Rgba8::rgb(0x12, 0x34, 0x56));
    ok(&mut s, "set_palette", json!({"from_image": 4, "locked": false}));
    assert!(err(&mut s, "set_palette", json!({"palette": "neon"})).contains("PICO-8"));
    assert!(err(&mut s, "set_palette", json!({"set": {"z": "red"}})).contains("no color"));
    assert!(err(&mut s, "set_palette", json!({"ramp": ["a", "b"]})).contains("HOW MANY"));
    assert!(err(&mut s, "set_palette", json!({"palette": "CGA", "from_image": 3})).contains("give one"));
}

#[test]
fn a_selection_is_made_changed_and_kept_to() {
    let mut s = start(8, 8);
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [2, 2, 3, 3], "fill": "b"}));
    let n = |s: &Session| s.state().selection.as_ref().map_or(0, |m| m.data().iter().filter(|&&v| v > 0).count());
    for (args, many) in [
        (json!({"what": "layer"}), 9),
        (json!({"what": "border"}), 8),
        (json!({"what": "layer"}), 9),
        (json!({"what": "grow"}), 21),
        (json!({"what": "shrink"}), 9),
        (json!({"what": "invert"}), 55),
        (json!({"what": "all"}), 64),
        (json!({"what": "color", "color": "b"}), 9),
        (json!({"what": "color", "color": "transparent"}), 55),
        (json!({"what": "wand", "at": [3, 3]}), 9),
        (json!({"what": "rect", "rect": [0, 0, 4, 4]}), 16),
        (json!({"what": "rect", "rect": [3, 3, 4, 4], "mode": "add"}), 31),
        (json!({"what": "layer", "mode": "subtract"}), 24),
        (json!({"what": "rect", "rect": [0, 0, 2, 2], "mode": "intersect"}), 4),
        (json!({"what": "polygon", "points": [[0, 0], [2, 0], [0, 2]]}), 6),
        (json!({"what": "ellipse", "rect": [0, 0, 2, 2]}), 4),
    ] {
        ok(&mut s, "select", args.clone());
        assert_eq!(n(&s), many, "{args}");
        let whole = s.state().selection.as_ref().unwrap().data().iter().all(|&v| v == 0 || v == 255);
        assert!(whole, "{args}: no pixel is half selected");
    }
    assert!(err(&mut s, "select", json!({"what": "color", "color": "d"})).contains("no pixels"));
    assert!(err(&mut s, "select", json!({"what": "wand"})).contains("\"at\""));
    ok(&mut s, "fill", json!({"color": "a"}));
    assert_eq!(px(&s, "Layer 1", 3, 3), Rgba8::rgb(255, 0, 0));
    ok(&mut s, "select", json!({"what": "feather", "by": 2}));
    ok(&mut s, "select", json!({"what": "border"}));
    ok(&mut s, "select", json!({"what": "none"}));
    assert!(err(&mut s, "select", json!({"what": "grow"})).contains("nothing is selected"));
}

#[test]
fn what_is_on_a_layer_moves_turns_and_grows() {
    let mut s = start(8, 8);
    let ell = json!({"rows": ["a..", "bcd"], "at": [1, 1]});
    ok(&mut s, "draw_pixels", ell);
    let first = print(&s);
    let turned = |s: &mut Session, args: Value| {
        ok(s, "transform", args);
        rows(s, json!({}))
    };
    assert_eq!(turned(&mut s, json!({"action": "flip_h"})), ["..a", "dcb"]);
    assert_eq!(turned(&mut s, json!({"action": "flip_h"})), ["a..", "bcd"]);
    assert_eq!(print(&s), first, "flipped twice is as it was, in its place");
    assert_eq!(turned(&mut s, json!({"action": "flip_v"})), ["bcd", "a.."]);
    ok(&mut s, "history", json!({"action": "undo"}));
    assert_eq!(turned(&mut s, json!({"action": "rotate", "angle": 90})), ["ba", "c.", "d."]);
    ok(&mut s, "history", json!({"action": "undo"}));
    assert_eq!(turned(&mut s, json!({"action": "scale", "factor": [1, 2]})), ["a..", "a..", "bcd", "bcd"]);
    ok(&mut s, "history", json!({"action": "undo"}));
    ok(&mut s, "transform", json!({"action": "move", "to": [5, 6]}));
    assert_eq!(px(&s, "Layer 1", 5, 6), Rgba8::BLACK);
    // pushed off the edge and back again: nothing is lost
    let said = ok(&mut s, "transform", json!({"action": "move", "by": [2, 0]})).text;
    assert!(said.contains("off the canvas"), "{said}");
    ok(&mut s, "transform", json!({"action": "move", "by": [-6, -5]}));
    assert_eq!(rows(&mut s, json!({})), ["a..", "bcd"]);
    assert_eq!(print(&s), first);
    // about the canvas's middle
    ok(&mut s, "transform", json!({"action": "flip_h", "about": "canvas"}));
    assert_eq!(px(&s, "Layer 1", 6, 1), Rgba8::BLACK);
    ok(&mut s, "history", json!({"action": "undo"}));
    ok(&mut s, "transform", json!({"action": "rotate", "angle": 180, "about": "canvas"}));
    assert_eq!(px(&s, "Layer 1", 6, 6), Rgba8::BLACK);
    ok(&mut s, "history", json!({"action": "undo"}));
    // any angle keeps to the colors there are
    ok(&mut s, "transform", json!({"action": "rotate", "angle": 30}));
    let colors: BTreeSet<Vec<u8>> =
        s.state().layers[0].raster.to_rgba().chunks(4).filter(|p| p[3] > 0).map(<[u8]>::to_vec).collect();
    assert!(!colors.is_empty() && colors.iter().all(|c| c[3] == 255), "{colors:?}");
    ok(&mut s, "history", json!({"action": "undo"}));
    // only the selected pixels, and the selection goes with them
    ok(&mut s, "select", json!({"what": "rect", "rect": [1, 2, 1, 1]}));
    ok(&mut s, "transform", json!({"action": "move", "by": [0, 3]}));
    assert_eq!(rows(&mut s, json!({})), ["a..", ".cd", "...", "...", "b.."]);
    assert!(s.state().selection.as_ref().unwrap().get(1, 5) == 255);
    assert!(err(&mut s, "transform", json!({"action": "move"})).contains("\"by\""));
    assert!(err(&mut s, "transform", json!({"action": "scale", "factor": 0})).contains("over 0"));
    ok(&mut s, "add_layer", json!({"name": "bare"}));
    ok(&mut s, "select", json!({"what": "none"}));
    assert!(err(&mut s, "transform", json!({"action": "flip_h"})).contains("nothing on"));
}

#[test]
fn several_frames_are_edited_at_once_and_a_shared_picture_once() {
    let mut s = start(6, 1);
    ok(&mut s, "draw_pixels", json!({"rows": ["a"]}));
    ok(&mut s, "frames", json!({"action": "add", "count": 3}));
    ok(&mut s, "frames", json!({"action": "link", "frame": [1, 2]}));
    ok(&mut s, "transform", json!({"action": "move", "by": [1, 0], "frame": "all"}));
    for f in 1..=4 {
        assert_eq!(rows(&mut s, json!({"frame": f, "region": [0, 0, 3, 1]})), [".a."], "frame {f}");
    }
    let said =
        ok(&mut s, "frames", json!({"action": "tag", "name": "walk", "frame": [2, 3], "direction": "pingpong"})).text;
    assert!(said.contains("frames 2 to 3") && said.contains("linked frames: 2 to 1"), "{said}");
    ok(&mut s, "fill", json!({"color": "c", "frame": "walk"}));
    let first = |s: &mut Session, f: u32| rows(s, json!({"frame": f, "region": [0, 0, 1, 1]}))[0].clone();
    assert_eq!([1, 2, 3, 4].map(|f| first(&mut s, f)), ["c", "c", "c", "."]);
    ok(&mut s, "frames", json!({"action": "unlink", "frame": 2}));
    ok(&mut s, "frames", json!({"action": "clear", "frame": 2}));
    assert_eq!([1, 2].map(|f| first(&mut s, f)), ["c", "."]);
    ok(&mut s, "frames", json!({"action": "duration", "frame": "all", "ms": 80}));
    ok(&mut s, "frames", json!({"action": "move", "frame": 4, "to": 1}));
    assert_eq!([1, 2, 3, 4].map(|f| first(&mut s, f)), [".", "c", ".", "c"]);
    ok(&mut s, "frames", json!({"action": "reverse"}));
    assert_eq!([1, 2, 3, 4].map(|f| first(&mut s, f)), ["c", ".", "c", "."]);
    ok(&mut s, "frames", json!({"action": "untag", "name": "walk"}));
    ok(&mut s, "frames", json!({"action": "delete", "frame": [2, 4]}));
    assert_eq!(s.state().frame_count(), 2);
    assert!(s.state().frames.iter().all(|f| f.duration_ms == 80));
    // showing a frame is no step of its own
    let steps = s.doc.history.len();
    ok(&mut s, "frames", json!({"action": "show", "frame": 2}));
    assert_eq!((s.doc.history.len(), s.state().frame), (steps, 1));
    assert!(err(&mut s, "frames", json!({"action": "delete", "frame": "all"})).contains("one frame"));
    assert!(err(&mut s, "frames", json!({"action": "show", "frame": "run"})).contains("tag"));
    assert!(err(&mut s, "frames", json!({"action": "link", "frame": 1})).contains("two frames"));
    assert!(err(&mut s, "frames", json!({"action": "duration"})).contains("\"ms\""));
}

#[test]
fn the_canvas_is_cropped_resized_and_turned() {
    let mut s = start(8, 6);
    ok(&mut s, "draw_pixels", json!({"rows": ["ab"], "at": [2, 1]}));
    let size = |s: &Session| (s.state().width, s.state().height);
    ok(&mut s, "canvas", json!({"action": "resize", "size": [10, 6], "anchor": "top_right"}));
    assert_eq!((size(&s), px(&s, "Layer 1", 4, 1)), ((10, 6), Rgba8::BLACK));
    ok(&mut s, "canvas", json!({"action": "trim"}));
    assert_eq!(size(&s), (2, 1));
    ok(&mut s, "canvas", json!({"action": "scale", "factor": 3}));
    assert_eq!((size(&s), rows(&mut s, json!({}))), ((6, 3), vec!["aaabbb".to_string(); 3]));
    ok(&mut s, "canvas", json!({"action": "rotate", "angle": 90}));
    assert_eq!((size(&s), px(&s, "Layer 1", 0, 0)), ((3, 6), Rgba8::BLACK));
    ok(&mut s, "canvas", json!({"action": "flip_v"}));
    assert_eq!(px(&s, "Layer 1", 0, 5), Rgba8::BLACK);
    ok(&mut s, "canvas", json!({"action": "crop", "rect": [0, 4, 3, 2]}));
    assert_eq!(size(&s), (3, 2));
    // (undone through every size it had)
    ok(&mut s, "history", json!({"action": "undo", "steps": 6}));
    assert_eq!((size(&s), px(&s, "Layer 1", 2, 1)), ((8, 6), Rgba8::BLACK));
    assert!(err(&mut s, "canvas", json!({"action": "rotate", "angle": 45})).contains("transform"));
    assert!(err(&mut s, "canvas", json!({"action": "resize", "size": [20000, 4]})).contains("16384"));
    assert!(err(&mut s, "canvas", json!({"action": "crop", "rect": [50, 50, 2, 2]})).contains("outside"));
    assert!(err(&mut s, "canvas", json!({"action": "crop"})).contains("rect"));
}

#[test]
fn every_filter_runs_and_wrong_settings_are_refused() {
    let mut s = start(16, 16);
    let blob = json!({"shape": "ellipse", "rect": [4, 4, 8, 8], "fill": "b", "line": "a"});
    ok(&mut s, "draw_shape", blob);
    for id in filters::ids() {
        let settings = if id == "replace_color" { json!({"from": "b", "to": "c"}) } else { json!({}) };
        ok(&mut s, "apply_filter", json!({"filter": id, "settings": settings}));
        ok(&mut s, "history", json!({"action": "undo"}));
        assert!(ok(&mut s, "guide", json!({"topic": "filters"})).text.contains(&format!("**{id}**")));
    }
    // a hard line, one pixel wide, all of it the color asked for
    ok(&mut s, "canvas", json!({"action": "resize", "size": [5, 5]}));
    ok(&mut s, "fill", json!({"color": "transparent"}));
    ok(&mut s, "draw_pixels", json!({"rows": ["b"], "at": [2, 2]}));
    ok(&mut s, "apply_filter", json!({"filter": "pixel_outline", "settings": {"color": "d"}}));
    assert_eq!(rows(&mut s, json!({})), [".d.", "dbd", ".d."]);
    ok(&mut s, "history", json!({"action": "undo"}));
    ok(&mut s, "apply_filter", json!({"filter": "pixel_outline", "settings": {"color": "d", "corners": true}}));
    assert_eq!(rows(&mut s, json!({})), ["ddd", "dbd", "ddd"]);
    ok(&mut s, "apply_filter", json!({"filter": "pixel_outline", "settings": {"color": "a", "inside": true}}));
    assert_eq!(rows(&mut s, json!({})), ["aaa", "aba", "aaa"]);
    // settings: words in small letters, colors as everywhere, and limits
    ok(&mut s, "apply_filter", json!({"filter": "offset", "settings": {"dx": 1, "edge": "wrap"}}));
    ok(&mut s, "apply_filter", json!({"filter": "gradient_map", "settings": {"colors": ["a", "#ffffff"]}}));
    ok(&mut s, "apply_filter", json!({"filter": "levels", "settings": {"rgb": {"in_gamma": 1.4}}}));
    assert!(err(&mut s, "apply_filter", json!({"filter": "blur"})).contains("box_blur"));
    assert!(
        err(&mut s, "apply_filter", json!({"filter": "box_blur", "settings": {"radius": 9999}})).contains("1 to 100")
    );
    assert!(err(&mut s, "apply_filter", json!({"filter": "box_blur", "settings": {"radius": 1.5}})).contains("whole"));
    assert!(err(&mut s, "apply_filter", json!({"filter": "box_blur", "settings": {"size": 2}})).contains("radius"));
    assert!(err(&mut s, "apply_filter", json!({"filter": "offset", "settings": {"edge": "bounce"}})).contains("Wrap"));
    assert!(
        err(&mut s, "apply_filter", json!({"filter": "sharpen", "settings": {"amount": 2}})).contains("no settings")
    );
    assert!(err(&mut s, "apply_filter", json!({"filter": "replace_color"})).contains("\"from\""));
}

#[test]
fn a_render_shows_the_pixels_enlarged_with_their_places() {
    let mut s = start(4, 4);
    ok(&mut s, "draw_pixels", json!({"rows": ["b"], "at": [1, 2]}));
    let red = Rgba8::rgb(255, 0, 0);
    let plain = picture(&ok(&mut s, "render", json!({"zoom": 10})));
    assert_eq!((plain.width(), plain.height()), (40, 40));
    assert_eq!([(10, 20), (19, 29)].map(|(x, y)| plain.get_pixel(x, y)), [red; 2]);
    assert_ne!(plain.get_pixel(9, 20), red);
    // the default is as large as fits
    assert_eq!(picture(&ok(&mut s, "render", json!({"size": 256}))).width(), 256);
    // a grid has room for its numbers, and the pixel's middle is still its color
    let grid = picture(&ok(&mut s, "render", json!({"zoom": 10, "grid": 2})));
    assert_eq!(grid.width(), 40 + render::MARGIN);
    let m = render::MARGIN as i32;
    assert_eq!(grid.get_pixel(m + 15, m + 25), red);
    assert_ne!(grid.get_pixel(m + 20, m + 25), red, "a line on the edge of pixel 2");
    // a part, a flat background, one layer, three by three
    let part = picture(&ok(&mut s, "render", json!({"region": [1, 2, 1, 1], "zoom": 4})));
    assert_eq!((part.width(), part.get_pixel(0, 0)), (4, red));
    let flat = picture(&ok(&mut s, "render", json!({"zoom": 1, "background": "#00ff00"})));
    assert_eq!(flat.get_pixel(0, 0), Rgba8::rgb(0, 255, 0));
    ok(&mut s, "add_layer", json!({"name": "over"}));
    ok(&mut s, "fill", json!({"color": "d"}));
    ok(&mut s, "set_layer", json!({"visible": false}));
    let over = picture(&ok(&mut s, "render", json!({"zoom": 1, "layer": "over"})));
    assert_eq!(over.get_pixel(1, 2), Rgba8::rgb(0, 0, 255));
    assert!(!s.state().active_layer().visible(), "looking at it does not show it");
    assert_eq!(picture(&ok(&mut s, "render", json!({"zoom": 1, "tiled": true}))).get_pixel(5, 6), red);
    // frames side by side; the selection's edge
    ok(&mut s, "frames", json!({"action": "add"}));
    ok(&mut s, "render", json!({"frame": "all"}));
    ok(&mut s, "select", json!({"what": "rect", "rect": [0, 0, 2, 2]}));
    let picked = picture(&ok(&mut s, "render", json!({"zoom": 8, "selection": true})));
    assert!([Rgba8::WHITE, Rgba8::BLACK].contains(&picked.get_pixel(0, 0)));
    // too large, and larger than a picture may be
    ok(&mut s, "canvas", json!({"action": "scale", "size": [3000, 1000]}));
    assert!(err(&mut s, "render", json!({"zoom": 2})).contains("region"));
    let small = picture(&ok(&mut s, "render", json!({})));
    assert_eq!((small.width(), small.height()), (750, 250));
    assert!(err(&mut s, "read_pixels", json!({"region": [0, 0, 3000, 1000]})).contains("16384"));
}

#[test]
fn history_goes_back_forth_and_to_a_checkpoint() {
    let mut s = start(2, 1);
    ok(&mut s, "draw_pixels", json!({"rows": ["a"]}));
    let one = print(&s);
    ok(&mut s, "history", json!({"action": "checkpoint", "name": "one"}));
    let two = json!({"calls": [
        {"tool": "draw_pixels", "arguments": {"rows": [".b"]}},
        {"tool": "canvas", "arguments": {"action": "resize", "size": [4, 4]}},
        {"tool": "render"},
    ]});
    let said = ok(&mut s, "batch", two);
    assert_eq!(said.images.len(), 1);
    assert!(said.text.contains("2. canvas:"));
    let after = print(&s);
    ok(&mut s, "history", json!({"action": "undo"}));
    assert_eq!(print(&s), one, "a batch is one step");
    ok(&mut s, "history", json!({"action": "redo"}));
    assert_eq!(print(&s), after);
    ok(&mut s, "history", json!({"action": "restore", "name": "one"}));
    assert_eq!(print(&s), one);
    ok(&mut s, "history", json!({"action": "undo"}));
    assert_eq!(print(&s), after, "and a restore is undone");
    let said = ok(&mut s, "history", json!({})).text;
    assert!(said.contains("Batch of 3  <- here") && said.contains("\"one\""), "{said}");
    assert!(err(&mut s, "history", json!({"action": "restore", "name": "two"})).contains("\"one\""));
    ok(&mut s, "history", json!({"action": "undo", "steps": 50}));
    assert!(err(&mut s, "history", json!({"action": "undo"})).contains("nothing to undo"));
}

#[test]
fn documents_are_saved_opened_and_turned_into_other_formats() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).display().to_string();
    let mut s = start(4, 4);
    ok(&mut s, "draw_pixels", json!({"rows": ["ab", "cd"]}));
    ok(&mut s, "add_layer", json!({"name": "top"}));
    ok(&mut s, "frames", json!({"action": "add", "ms": 50}));
    assert!(err(&mut s, "save_document", json!({})).contains("path"));
    assert!(err(&mut s, "save_document", json!({"path": at("a.png")})).contains("export"));
    // (no extension: the app's own; a folder that is not there is made)
    ok(&mut s, "save_document", json!({"path": at("new/a")}));
    assert!(!s.doc.is_modified() && Path::new(&at("new/a.qsk")).is_file());
    let whole = print(&s);
    let said = ok(&mut s, "save_document", json!({"path": at("a.ase"), "copy": true})).text;
    assert!(said.contains("Aseprite"), "{said}");
    ok(&mut s, "fill", json!({"color": "b"}));
    ok(&mut s, "save_document", json!({}));
    assert_eq!(s.doc.path.as_deref(), Some(Path::new(&at("new/a.qsk"))), "a copy is not the document's own file");
    // someone else's file, and one changed behind its back
    std::fs::write(at("theirs.qsk"), "x").unwrap();
    assert!(err(&mut s, "save_document", json!({"path": at("theirs.qsk")})).contains("overwrite"));
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    std::fs::File::options().write(true).open(at("new/a.qsk")).unwrap().set_modified(later).unwrap();
    assert!(err(&mut s, "save_document", json!({})).contains("changed by something else"));
    ok(&mut s, "save_document", json!({"overwrite": true}));
    ok(&mut s, "open_document", json!({"path": at("a.ase")}));
    assert_eq!((s.state().layers.len(), s.state().frame_count()), (2, 2));
    assert_eq!(rows(&mut s, json!({"layer": "Layer 1"})), ["ab", "cd"]);
    ok(&mut s, "open_document", json!({"path": at("new/a.qsk")}));
    ok(&mut s, "fill", json!({"color": "transparent", "layers": "top"}));
    assert_eq!(print(&s).len(), whole.len());
    assert!(err(&mut s, "open_document", json!({"path": at("a.ase")})).contains("discard"));
    assert!(err(&mut s, "open_document", json!({"path": at("none.qsk"), "discard": true})).contains("no file"));
    assert!(err(&mut s, "open_document", json!({"path": at("theirs.qsk"), "discard": true})).contains("reading"));
}

#[test]
fn pictures_sheets_tilesets_and_palettes_are_exported() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name).display().to_string();
    let mut s = start(4, 2);
    ok(&mut s, "draw_pixels", json!({"rows": ["ab..", "...."]}));
    ok(&mut s, "add_layer", json!({"name": "top"}));
    ok(&mut s, "draw_pixels", json!({"rows": ["...d"]}));
    ok(&mut s, "export", json!({"path": at("one.png"), "scale": 3}));
    let one = image_io::import(Path::new(&at("one.png"))).unwrap();
    assert_eq!((one.width(), one.height(), one.get_pixel(5, 2)), (12, 6, Rgba8::rgb(255, 0, 0)));
    ok(&mut s, "export", json!({"path": at("top.png"), "layer": "top"}));
    let top = image_io::import(Path::new(&at("top.png"))).unwrap();
    assert_eq!((top.get_pixel(0, 0).a, top.get_pixel(3, 0)), (0, Rgba8::rgb(0, 0, 255)));
    assert!(ok(&mut s, "export", json!({"path": at("one.jpg")})).text.contains("white"));
    // its own file is written over, another's is not
    ok(&mut s, "export", json!({"path": at("one.png")}));
    std::fs::write(at("theirs.png"), "x").unwrap();
    assert!(err(&mut s, "export", json!({"path": at("theirs.png")})).contains("overwrite"));
    assert_eq!(std::fs::read(at("theirs.png")).unwrap(), b"x");
    // frames
    ok(&mut s, "frames", json!({"action": "add", "count": 2}));
    ok(&mut s, "frames", json!({"action": "tag", "name": "run", "frame": [1, 2]}));
    assert!(ok(&mut s, "export", json!({"path": at("a.gif")})).text.contains("3 frames"));
    assert!(ok(&mut s, "export", json!({"path": at("a.apng"), "frame": "run"})).text.contains("2 frames"));
    ok(&mut s, "export", json!({"path": at("f.png"), "kind": "frames"}));
    assert!(Path::new(&at("f_0003.png")).is_file());
    ok(&mut s, "export", json!({"path": at("sheet.png"), "kind": "sheet", "layout": "horizontal", "padding": 1}));
    assert_eq!(image_io::import(Path::new(&at("sheet.png"))).unwrap().width(), 14);
    let sheet: Value = serde_json::from_str(&std::fs::read_to_string(at("sheet.json")).unwrap()).unwrap();
    assert_eq!(sheet["meta"]["frameTags"][0]["name"], "run");
    // a tileset: two tiles, and the empty one
    let said = ok(&mut s, "export", json!({"path": at("tiles.png"), "kind": "tileset", "cell": [2, 2]})).text;
    assert!(said.contains("3 tiles"), "{said}");
    assert_eq!(std::fs::read_to_string(at("tiles.csv")).unwrap(), "1,2");
    ok(&mut s, "export", json!({"path": at("p.gpl")}));
    ok(&mut s, "set_palette", json!({"palette": "CGA"}));
    ok(&mut s, "set_palette", json!({"file": at("p.gpl")}));
    assert_eq!(s.state().palette.len(), 4);
    for (args, why) in [
        (json!({"path": at("a.qsk")}), "save_document"),
        (json!({"path": at("a.xyz")}), ".png"),
        (json!({"path": at("a.jpg"), "kind": "sheet"}), ".png"),
        (json!({"path": at("t.png"), "kind": "tileset"}), "cell"),
        (json!({"path": at("b.png"), "frame": "all"}), "sheet"),
        (json!({"path": at("b.png"), "scale": 40}), "1 to 16"),
    ] {
        assert!(err(&mut s, "export", args.clone()).contains(why), "{args}");
    }
    // a sheet cut into frames, and a picture brought in as a layer
    let cut = json!({"path": at("sheet.png"), "cell": [4, 2], "count": 2, "ms": 70, "discard": true});
    ok(&mut s, "open_document", cut);
    assert_eq!((s.state().frame_count(), s.state().frames[0].duration_ms), (2, 70));
    assert!(s.doc.path.is_none(), "saving does not write over the sheet");
    let said = ok(&mut s, "add_layer", json!({"image": at("one.png"), "at": [2, 0]})).text;
    assert!(said.contains("\"one\"") && said.contains("hangs off"), "{said}");
}

#[test]
fn the_guide_and_the_scene_say_what_there_is() {
    let mut s = start(4, 4);
    ok(&mut s, "add_layer", json!({"name": "ink", "opacity": 0.25, "clipped": true}));
    ok(&mut s, "select", json!({"what": "rect", "rect": [1, 1, 2, 2]}));
    let said = ok(&mut s, "scene", json!({})).text;
    for what in ["4 x 4 pixels", "\"ink\"", "active", "opacity 0.25", "clipped", "2 x 2 at (1, 1)", "a = #000000"] {
        assert!(said.contains(what), "{what} is not in:\n{said}");
    }
    assert!(ok(&mut s, "guide", json!({})).text.contains("## Recipes"));
    assert!(ok(&mut s, "guide", json!({"topic": "recipes"})).text.starts_with("## Recipes"));
    assert!(err(&mut s, "guide", json!({"topic": "cooking"})).contains("Recipes"));
}

#[test]
fn a_flat_shape_is_shaded_from_the_side_the_light_is_on() {
    let mut s = start(24, 24);
    ok(&mut s, "draw_shape", json!({"shape": "ellipse", "rect": [2, 2, 16, 16], "fill": "b"}));
    let ramp = json!(["#000000", "#ff0000", "#00ff00"]);
    let said = ok(&mut s, "shade", json!({"colors": ramp})).text;
    assert!(said.contains("in 1 piece") && said.contains("a #000000, b #ff0000, c #00ff00"), "{said}");
    // a ball lit from the top left: light there, dark at the bottom right, the middle between
    assert_eq!(px(&s, "Layer 1", 6, 6), Rgba8::rgb(0, 255, 0));
    assert_eq!(px(&s, "Layer 1", 15, 15), Rgba8::BLACK);
    let n = |s: &Session, c: Rgba8| s.state().rect().iter().filter(|&(x, y)| px(s, "Layer 1", x, y) == c).count();
    let each = [Rgba8::BLACK, Rgba8::rgb(255, 0, 0), Rgba8::rgb(0, 255, 0)].map(|c| n(&s, c));
    assert!(each.iter().all(|n| *n > 20), "{each:?}");
    let light = ok(&mut s, "check_art", json!({})).text;
    assert!(!light.contains("Lone") && !light.contains("Pinholes"), "{light}");
    // the same from the other side is its mirror image
    let was = rows(&mut s, json!({}));
    ok(&mut s, "shade", json!({"colors": ["a", "b", "c"], "light": "top_right"}));
    ok(&mut s, "canvas", json!({"action": "flip_h"}));
    assert_eq!(rows(&mut s, json!({})), was);
    // a bevel: a light rim and a dark one, and nothing inside; two pieces apart, an outline kept
    ok(&mut s, "fill", json!({"color": "transparent"}));
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [0, 0, 5, 4], "fill": "b"}));
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [0, 6, 5, 5], "fill": "b", "line": "d"}));
    let ramp = json!(["a", "b", "c"]);
    let said = ok(&mut s, "shade", json!({"form": "bevel", "colors": ramp, "only": "b"})).text;
    assert!(said.contains("in 2 pieces"), "{said}");
    assert_eq!(rows(&mut s, json!({"region": [0, 0, 5, 4]})), ["ccccb", "cbbba", "cbbba", "baaaa"]);
    assert_eq!(rows(&mut s, json!({"region": [0, 6, 5, 5]})), ["ddddd", "dccbd", "dcbad", "dbaad", "ddddd"]);
    // with no colors, a shadow and a light are made and join the palette
    ok(&mut s, "shade", json!({"only": "d"}));
    assert_eq!(s.state().palette.len(), 6);
    ok(&mut s, "set_palette", json!({"locked": true}));
    assert!(err(&mut s, "shade", json!({"only": "b"})).contains("locked"));
    assert!(err(&mut s, "shade", json!({"only": "#123456", "colors": ["a", "b"]})).contains("draw the flat shape"));
    assert!(err(&mut s, "shade", json!({"colors": ["a"]})).contains("2 to 8"));
    assert!(err(&mut s, "shade", json!({"size": 2})).contains("bevel"));
    assert!(err(&mut s, "shade", json!({"form": "bevel", "light": "front"})).contains("side"));
}

#[test]
fn patterns_and_banded_gradients_use_only_the_colors_given() {
    let mut s = start(8, 8);
    let pattern = |s: &mut Session, p: Value| {
        ok(s, "fill", json!({"color": "d"}));
        ok(s, "fill", json!({ "pattern": p }));
        rows(s, json!({}))
    };
    let checker = pattern(&mut s, json!({"kind": "checker", "colors": ["a", "b"], "size": 2}));
    assert_eq!(&checker[1..3], ["aabbaabb", "bbaabbaa"]);
    let one = pattern(&mut s, json!({"kind": "stripes", "colors": ["a"], "direction": "vertical"}));
    assert_eq!(one[0], "adadadad", "one color leaves the rest");
    let bricks = pattern(&mut s, json!({"kind": "bricks", "colors": ["b", "a", "c"], "size": [4, 3]}));
    let want = ["cccaccca", "bbbabbba", "aaaaaaaa", "cacccacc", "babbbabb", "aaaaaaaa"];
    assert_eq!(&bricks[..6], want);
    let half = pattern(&mut s, json!({"kind": "dither", "colors": ["a", "b"], "amount": 0.25}));
    assert_eq!(half.concat().matches('a').count(), 16);
    let lumps = pattern(&mut s, json!({"kind": "noise", "colors": ["a", "b"], "size": 4, "seed": 3}));
    assert_eq!(lumps.concat().matches('a').count(), 32, "shares alike");
    assert_eq!(lumps, pattern(&mut s, json!({"kind": "noise", "colors": ["a", "b"], "size": 4, "seed": 3})));
    let dots = pattern(&mut s, json!({"kind": "scatter", "colors": ["a"], "amount": 0.5})).concat();
    let at = |x: i32, y: i32| dots.as_bytes()[(y.rem_euclid(8) * 8 + x.rem_euclid(8)) as usize] == b'a';
    assert!(dots.contains('a'));
    for (x, y) in s.state().rect().iter().filter(|&(x, y)| at(x, y)) {
        assert!(!at(x + 1, y) && !at(x, y + 1) && !at(x + 1, y + 1) && !at(x - 1, y + 1), "{x} {y} touches another");
    }
    // within the selection
    ok(&mut s, "fill", json!({"color": "d"}));
    ok(&mut s, "select", json!({"what": "rect", "rect": [0, 0, 2, 1]}));
    ok(&mut s, "fill", json!({"pattern": {"kind": "checker", "colors": ["a", "b"]}}));
    assert_eq!(rows(&mut s, json!({}))[0], "abdddddd");
    ok(&mut s, "select", json!({"what": "none"}));
    // a gradient in bands
    let g = |style: &str| json!({"gradient": {"from": [0, 0], "to": [7, 0], "colors": ["a", "b"], "style": style}});
    ok(&mut s, "fill", g("hard"));
    assert_eq!(rows(&mut s, json!({}))[0], "aaaabbbb");
    ok(&mut s, "fill", g("bayer4"));
    let all = rows(&mut s, json!({})).concat();
    assert!(all.chars().all(|c| "ab".contains(c)) && all.matches('a').count() == 32, "{all}");
    assert!(err(&mut s, "fill", json!({"pattern": {"kind": "plaid", "colors": ["a"]}})).contains("bricks"));
    assert!(err(&mut s, "fill", json!({"pattern": {"kind": "bricks", "colors": ["a"]}})).contains("2 to 3"));
    assert!(err(&mut s, "fill", json!({"pattern": {"kind": "noise"}})).contains("colors"));
    assert!(err(&mut s, "fill", json!({"color": "a", "pattern": {"kind": "noise"}})).contains("leave out"));
    assert!(err(&mut s, "fill", json!({"pattern": {"kind": "noise", "colors": ["a"], "scale": 2}})).contains("size"));
}

#[test]
fn a_piece_is_stamped_flipped_turned_and_recolored() {
    let mut s = start(12, 6);
    ok(&mut s, "draw_pixels", json!({"rows": ["ab", "c."]}));
    ok(&mut s, "add_layer", json!({"name": "copies"}));
    ok(&mut s, "stamp", json!({"from": "Layer 1", "at": [[3, 0], [6, 0]]}));
    ok(&mut s, "stamp", json!({"from": "Layer 1", "at": [9, 0], "flip": "h", "swap": {"c": "d"}}));
    ok(&mut s, "stamp", json!({"from": "Layer 1", "at": [0, 4], "turn": 90}));
    ok(&mut s, "stamp", json!({"from": "Layer 1", "region": [0, 0, 1, 1], "at": [4, 4]}));
    let want = ["...ab.ab.ba.", "...c..c...d.", "............", "............", "ca..a.......", ".b.........."];
    assert_eq!(rows(&mut s, json!({"region": [0, 0, 12, 6]})), want);
    // from one frame to another; partly off
    ok(&mut s, "frames", json!({"action": "add", "copy": false}));
    let said = ok(&mut s, "stamp", json!({"from": "Layer 1", "from_frame": 1, "at": [11, 0]})).text;
    assert!(said.contains("fell outside"), "{said}");
    assert_eq!(px(&s, "copies", 11, 0), Rgba8::BLACK);
    assert!(err(&mut s, "stamp", json!({"from": "Layer 1", "at": [0, 0]})).contains("empty"));
    assert!(err(&mut s, "stamp", json!({"from_frame": 1, "at": [40, 0]})).contains("outside"));
    assert!(err(&mut s, "stamp", json!({"from_frame": 1, "at": "here"})).contains("[x, y]"));
    assert!(err(&mut s, "stamp", json!({"from_frame": 1, "at": [0, 0], "turn": 45})).contains("transform"));
}

#[test]
fn text_is_written_in_whole_pixels() {
    let mut s = start(40, 24);
    ok(&mut s, "draw_text", json!({"text": "Hi", "color": "a"}));
    let hi = ["a...a..a.", "a...a....", "a...a.aa.", "aaaaa..a.", "a...a..a.", "a...a..a.", "a...a.aaa"];
    assert_eq!(rows(&mut s, json!({})), hi);
    ok(&mut s, "fill", json!({"color": "transparent"}));
    ok(&mut s, "draw_text", json!({"text": "a1\n!", "color": "b", "font": "small", "at": [39, 0], "align": "right"}));
    let small = [".b...b.", "b.b.bb.", "bbb..b.", "b.b..b.", "b.b.bbb", ".......", ".......", "......b"];
    assert_eq!(rows(&mut s, json!({}))[..8], small);
    assert_eq!(px(&s, "Layer 1", 39, 4), Rgba8::rgb(255, 0, 0), "its right edge is where it was put");
    ok(&mut s, "fill", json!({"color": "transparent"}));
    let one = json!({"text": ".", "color": "a", "font": "small", "outline": "b", "shadow": "c", "at": [2, 2]});
    ok(&mut s, "draw_text", one);
    assert_eq!(rows(&mut s, json!({})), ["bbb.", "babc", "bbbc", ".ccc"]);
    ok(&mut s, "fill", json!({"color": "transparent"}));
    ok(&mut s, "draw_text", json!({"text": "-", "color": "a", "scale": 3}));
    assert_eq!(rows(&mut s, json!({})), ["aaaaaaaaa"; 3]);
    // every sign of both fonts is there, and none is empty
    for font in ["small", "medium"] {
        for c in ('!'..='~').filter(|c| font == "medium" || !"$;@\\^`{}~".contains(*c)) {
            ok(&mut s, "fill", json!({"color": "transparent"}));
            ok(&mut s, "draw_text", json!({"text": c.to_string(), "color": "a", "font": font}));
            assert!(s.state().layers[0].raster.bounds().is_some_and(|b| b.x == 0), "{font} {c}");
        }
    }
    assert!(err(&mut s, "draw_text", json!({"text": "\u{e9}", "color": "a"})).contains("font has no"));
    assert!(err(&mut s, "draw_text", json!({"text": " ", "color": "a"})).contains("what to write"));
    assert!(err(&mut s, "draw_text", json!({"text": "x", "color": "a", "at": [99, 0]})).contains("outside"));
}

#[test]
fn a_curve_is_one_clean_line_or_thins_to_a_point() {
    let mut s = start(32, 32);
    ok(&mut s, "draw_shape", json!({"shape": "curve", "points": [[2, 28], [6, 10], [20, 14], [29, 3]], "line": "a"}));
    for (x, y) in [(2, 28), (6, 10), (20, 14), (29, 3)] {
        assert_eq!(px(&s, "Layer 1", x, y), Rgba8::BLACK, "it goes through ({x}, {y})");
    }
    let said = ok(&mut s, "check_art", json!({})).text;
    assert!(!said.contains("doubled") && !said.contains("Lone"), "{said}");
    ok(&mut s, "fill", json!({"color": "transparent"}));
    let tail = json!({"shape": "curve", "points": [[4, 16], [28, 16]], "line": "a", "width": 7, "end_width": 1});
    ok(&mut s, "draw_shape", tail);
    let tall = |x: i32| (0..32).filter(|&y| px(&s, "Layer 1", x, y).a > 0).count();
    assert!(tall(4) == 7 && tall(16) < 6 && tall(16) > 2 && tall(28) == 1, "{} {} {}", tall(4), tall(16), tall(28));
    assert!(err(
        &mut s,
        "draw_shape",
        json!({"shape": "line", "points": [[0, 0], [3, 3]], "line": "a", "end_width": 2})
    )
    .contains("curve"));
}

#[test]
fn the_check_finds_what_is_off_and_where() {
    let mut s = start(12, 12);
    let art = [
        "..bbbbbb....",
        ".bbbbbbbb...",
        ".bbb.bbbb...",
        ".bbbbbbbb...",
        ".bbbbbbab...",
        ".bbbbbbbb...",
        "..bbbbbb....",
    ];
    ok(&mut s, "draw_pixels", json!({"rows": art, "at": [0, 1]}));
    ok(&mut s, "draw_pixels", json!({"pixels": [[11, 11, "#12345680"], [11, 0, "#fe0101"]]}));
    let said = ok(&mut s, "check_art", json!({})).text;
    for what in [
        "Pinholes, one see-through pixel shut in on all sides: (4, 3)",
        "eyes or glints): (11, 0) (7, 5) (11, 11)",
        "soft at the edges: (11, 11)",
        "too alike to tell apart: ",
        "not in the palette: #12345680, #fe0101",
    ] {
        assert!(said.contains(what), "{what} is not in:\n{said}");
    }
    let near = ok(&mut s, "check_art", json!({"region": [0, 0, 10, 10]})).text;
    assert!(near.contains("mirror image (fine for shading): (4, 3) (2, 5)"), "{near}");
    // a doubled line, and a corner that is meant
    ok(&mut s, "fill", json!({"color": "transparent"}));
    ok(&mut s, "draw_pixels", json!({"rows": ["a....", "aa...", ".aa..", "..aaa", "....a"]}));
    let said = ok(&mut s, "check_art", json!({})).text;
    assert!(said.contains("doubled (jagged): take them out: (0, 1)"), "{said}");
    ok(&mut s, "fill", json!({"color": "transparent"}));
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [1, 1, 8, 8], "line": "a"}));
    assert!(ok(&mut s, "check_art", json!({})).text.contains("Nothing stands out"));
    // frames: one the same as another, and where each stands
    ok(&mut s, "frames", json!({"action": "add"}));
    let said = ok(&mut s, "check_art", json!({"frame": "all"})).text;
    assert!(said.contains("Frame 2 is the same as frame 1") && said.contains("2: x 1 to 8, y 1 to 8"), "{said}");
}

#[test]
fn an_outline_takes_its_shade_from_what_it_goes_round() {
    let mut s = start(5, 5);
    ok(&mut s, "set_palette", json!({"palette": ["#ff8080", "#802020", "#8080ff", "#202080"]}));
    ok(&mut s, "draw_pixels", json!({"rows": ["a", "c"], "at": [2, 1]}));
    ok(&mut s, "apply_filter", json!({"filter": "pixel_outline", "settings": {"selective": true}}));
    assert_eq!(rows(&mut s, json!({})), [".b.", "bab", "dcd", ".d."]);
    let both = json!({"filter": "pixel_outline", "settings": {"selective": true, "color": "a"}});
    assert!(err(&mut s, "apply_filter", both).contains("leave out"));
}

#[test]
fn a_render_shows_silhouettes_and_the_frames_beside() {
    let mut s = start(4, 1);
    ok(&mut s, "draw_pixels", json!({"rows": ["b..."]}));
    ok(&mut s, "frames", json!({"action": "add", "count": 2, "copy": false}));
    ok(&mut s, "draw_pixels", json!({"rows": [".b.."], "frame": 2}));
    ok(&mut s, "draw_pixels", json!({"rows": ["..b."], "frame": 3}));
    let on = |s: &mut Session, more: Value| picture(&ok(s, "render", more));
    let black = on(&mut s, json!({"zoom": 1, "frame": 2, "look": "silhouette"}));
    assert_eq!(black.get_pixel(1, 0), Rgba8::rgb(0x10, 0x10, 0x10));
    let gray = on(&mut s, json!({"zoom": 1, "frame": 2, "look": "gray"})).get_pixel(1, 0);
    assert!(gray.r == gray.g && gray.r > 0x60, "{gray:?}");
    let skin = on(&mut s, json!({"zoom": 1, "frame": 2, "onion": true, "background": "#000000"}));
    let [before, now, after, none] = [0, 1, 2, 3].map(|x| skin.get_pixel(x, 0));
    assert!(before.r > before.b && now == Rgba8::rgb(255, 0, 0) && after.b > after.r && none == Rgba8::BLACK);
    assert!(err(&mut s, "render", json!({"onion": true, "frame": "all"})).contains("one \"frame\""));
    ok(&mut s, "new_document", json!({"discard": true, "size": [2, 2]}));
    assert!(err(&mut s, "render", json!({"onion": true})).contains("only one"));
}

mod model;
