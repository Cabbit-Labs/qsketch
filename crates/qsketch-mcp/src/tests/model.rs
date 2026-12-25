use std::path::PathBuf;

use super::*;

/// A four-cornered face: its corners going round, and their UVs.
type Quad = ([[f32; 3]; 4], [[f32; 2]; 4]);

/// The corners of the UV rectangle from (`u0`, `v0`) to (`u1`, `v1`): top left, top right, bottom right, bottom left.
fn uv_rect(u0: f32, v0: f32, u1: f32, v1: f32) -> [[f32; 2]; 4] {
    [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]
}

/// A square of half side 1 facing +Z at depth `z`, moved `x` to the right.
fn facing(x: f32, z: f32) -> [[f32; 3]; 4] {
    [[x - 1.0, 1.0, z], [x + 1.0, 1.0, z], [x + 1.0, -1.0, z], [x - 1.0, -1.0, z]]
}

/// Writes a `.glb` of one node per part, with `texture` inside it.
fn glb(parts: &[(&str, &[Quad])], texture: Option<&[u8]>) -> Vec<u8> {
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut nodes, mut meshes) = (vec![], vec![], vec![], vec![]);
    let mut add = |bin: &mut Vec<u8>, data: &[u8]| {
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len()}));
        bin.extend_from_slice(data);
        bin.resize(bin.len().next_multiple_of(4), 0);
        views.len() - 1
    };
    for (name, quads) in parts {
        let bytes = |v: Vec<f32>| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
        let positions = bytes(quads.iter().flat_map(|q| q.0.concat()).collect());
        let uvs = bytes(quads.iter().flat_map(|q| q.1.concat()).collect());
        let indices: Vec<u8> = (0..quads.len() as u32)
            .flat_map(|q| [0, 3, 2, 0, 2, 1].map(|k| q * 4 + k))
            .flat_map(u32::to_le_bytes)
            .collect();
        for (data, kind, component, n) in [
            (&positions, "VEC3", 5126, quads.len() * 4),
            (&uvs, "VEC2", 5126, quads.len() * 4),
            (&indices, "SCALAR", 5125, quads.len() * 6),
        ] {
            let view = add(&mut bin, data);
            accessors.push(json!({"bufferView": view, "componentType": component, "count": n, "type": kind}));
        }
        let at = accessors.len() - 3;
        nodes.push(json!({"name": name, "mesh": meshes.len()}));
        meshes.push(json!({"primitives": [
            {"attributes": {"POSITION": at, "TEXCOORD_0": at + 1}, "indices": at + 2, "material": 0}
        ]}));
    }
    let mut root = json!({
        "asset": {"version": "2.0"}, "scene": 0,
        "scenes": [{"nodes": (0..nodes.len()).collect::<Vec<_>>()}],
        "nodes": nodes, "meshes": meshes, "accessors": accessors, "materials": [{}],
    });
    if let Some(png) = texture {
        let view = add(&mut bin, png);
        root["images"] = json!([{"bufferView": view}]);
        root["textures"] = json!([{"source": 0}]);
        root["materials"] = json!([{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]);
    }
    root["bufferViews"] = json!(views);
    root["buffers"] = json!([{"byteLength": bin.len()}]);
    wrap(&root, &bin)
}

fn wrap(root: &Value, bin: &[u8]) -> Vec<u8> {
    let mut text = root.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    for n in [2, (28 + text.len() + bin.len()) as u32, text.len() as u32, 0x4E4F_534A] {
        out.extend(n.to_le_bytes());
    }
    out.extend(&text);
    for n in [bin.len() as u32, 0x004E_4942] {
        out.extend(n.to_le_bytes());
    }
    out.extend(bin);
    out
}

fn written(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("thing.glb");
    std::fs::write(&path, bytes).unwrap();
    (dir, path)
}

fn png(w: u32, h: u32, color: Rgba8) -> Vec<u8> {
    let rgba: Vec<u8> = (0..w * h).flat_map(|_| [color.r, color.g, color.b, color.a]).collect();
    image_io::encode_png(w, h, &rgba).unwrap()
}

/// Two parts, each over a quarter of the texture: "Left" the top left one, "Right" the bottom right one.
fn two_parts(texture: Option<&[u8]>) -> Vec<u8> {
    let left = (facing(-1.0, 0.0), uv_rect(0.0, 0.0, 0.5, 0.5));
    let right = (facing(1.0, 0.0), uv_rect(0.5, 0.5, 1.0, 1.0));
    glb(&[("Left", &[left]), ("Right", &[right])], texture)
}

#[test]
fn a_model_says_what_it_holds_and_opens_its_texture_when_nothing_is_open() {
    let (_dir, path) = written(&two_parts(Some(&png(8, 8, Rgba8::rgb(200, 10, 10)))));
    let mut s = Session::default();
    let said = ok(&mut s, "model", json!({"path": path})).text;
    for want in ["2 parts", "4 triangles", "50% of the 8 x 8", "\"Left\": 2, x 0 to 3, y 0 to 3", "x 4 to 7, y 4 to 7"]
    {
        assert!(said.contains(want), "{want}: {said}");
    }
    assert_eq!((s.state().width, s.state().height), (8, 8));
    assert_eq!(px(&s, "Texture", 3, 3), Rgba8::rgb(200, 10, 10));
    assert_eq!(s.doc.history.len(), 1, "attaching and opening take no undo step");

    // it stays for another canvas, and says that the sizes differ
    let said = ok(&mut s, "new_document", json!({"size": [16, 16]})).text;
    assert!(said.contains("stays attached") && said.contains("texture is 8 x 8"), "{said}");
    let said = ok(&mut s, "model", json!({})).text;
    assert!(said.contains("of the 16 x 16") && said.contains("shares of the canvas"), "{said}");
    // a document has been made: the texture is opened only when asked for, and never over unsaved work
    ok(&mut s, "model", json!({"path": path}));
    assert_eq!(s.state().width, 16);
    ok(&mut s, "fill", json!({"at": [0, 0], "color": "#00ff00"}));
    assert!(err(&mut s, "model", json!({"open_texture": true})).contains("discard"));
    ok(&mut s, "model", json!({"open_texture": true, "discard": true}));
    assert_eq!(s.state().width, 8);

    assert!(ok(&mut s, "model", json!({"detach": true})).text.contains("Let go"));
    assert!(err(&mut s, "model", json!({})).contains("path"));
    assert!(err(&mut s, "model", json!({"detach": true})).contains("no model"));
}

#[test]
fn a_broken_model_is_refused_in_words() {
    let mut s = start(8, 8);
    let good = two_parts(None);
    for (bytes, want) in [
        (b"not a model".to_vec(), "glb"),
        (good[..good.len() / 2].to_vec(), "cut short"),
        // a node that is its own child twice over, which would be walked forever
        (wrap(&json!({"scenes": [{"nodes": [0]}], "nodes": [{"children": [0, 0]}]}), &[]), "more than once"),
        (wrap(&json!({"accessors": [{"count": 4_000_000_000u64}]}), &[]), "past the end"),
    ] {
        let (_dir, path) = written(&bytes);
        let said = err(&mut s, "model", json!({"path": path}));
        assert!(said.contains(want), "{want}: {said}");
    }
    assert!(err(&mut s, "model", json!({"path": "/no/such.glb"})).contains("no file"));
    let (_dir, path) = written(&good);
    assert!(err(&mut s, "model", json!({"path": path, "open_texture": true})).contains("no texture"));
    assert!(err(&mut s, "batch", json!({"calls": [{"tool": "model", "arguments": {"path": path}}]})).contains("batch"));
}

/// Whether the picture's pixel is one of the light lines.
fn lit(r: &Raster, x: i32, y: i32) -> bool {
    let c = r.get_pixel(x, y);
    c.r > 200 && c.g > 200 && c.b > 200
}

#[test]
fn render_draws_the_faces_edges_where_their_uvs_say() {
    // one face from a quarter to three quarters of the canvas, and one in the next repeat of the texture
    let middle = (facing(0.0, 0.0), uv_rect(0.25, 0.25, 0.75, 0.75));
    let beyond = (facing(3.0, 0.0), uv_rect(1.0, 0.0, 1.25, 0.25));
    let (_dir, path) = written(&glb(&[("Middle", &[middle]), ("Beyond", &[beyond])], None));
    let mut s = start(16, 16);
    ok(&mut s, "fill", json!({"at": [0, 0], "color": "#000000"}));
    assert!(err(&mut s, "render", json!({"uv": true})).contains("no model"));
    ok(&mut s, "model", json!({"path": path}));

    let r = picture(&ok(&mut s, "render", json!({"uv": "Middle", "zoom": 8})));
    for (x, y) in [(32, 32), (32, 64), (96, 64), (64, 32), (64, 96), (64, 64)] {
        assert!(lit(&r, x, y), "a line at {x}, {y}");
    }
    for (x, y) in [(16, 64), (64, 48), (112, 112), (4, 4)] {
        assert!(!lit(&r, x, y), "none at {x}, {y}");
    }
    // the face past the edge lies on the top left corner, and only when it is asked for
    assert!(!lit(&r, 0, 16));
    let reply = ok(&mut s, "render", json!({"uv": true, "zoom": 8}));
    assert!(reply.text.contains("repeating"), "{}", reply.text);
    assert!(lit(&picture(&reply), 0, 16) && lit(&picture(&reply), 32, 16));

    // a region shows its own part of them
    let r = picture(&ok(&mut s, "render", json!({"uv": "Mid*", "zoom": 8, "region": [4, 4, 8, 8]})));
    assert!(lit(&r, 0, 20) && lit(&r, 20, 0) && lit(&r, 63, 20) && lit(&r, 20, 63) && !lit(&r, 20, 40));
    assert!(err(&mut s, "render", json!({"uv": "Nose"})).contains("\"Middle\""));
}

#[test]
fn selecting_a_part_picks_the_pixels_its_faces_lie_on() {
    let (_dir, path) = written(&two_parts(None));
    let mut s = start(8, 8);
    assert!(err(&mut s, "select", json!({"what": "part", "part": "Left"})).contains("no model"));
    ok(&mut s, "model", json!({"path": path}));
    assert!(err(&mut s, "select", json!({"what": "part"})).contains("\"Left\""));
    assert!(err(&mut s, "select", json!({"what": "part", "part": "Middle"})).contains("\"Right\""));

    let picked = |s: &Session, x: i32, y: i32| s.state().selection.as_ref().unwrap().get(x, y) == 255;
    let count = |s: &Session| s.state().selection.as_ref().unwrap().data().iter().filter(|&&v| v > 0).count();
    ok(&mut s, "select", json!({"what": "part", "part": "Left"}));
    assert_eq!(count(&s), 16);
    assert!(picked(&s, 0, 0) && picked(&s, 3, 3) && !picked(&s, 4, 3) && !picked(&s, 3, 4));
    ok(&mut s, "fill", json!({"at": [0, 0], "color": "#ff0000"}));
    assert_eq!((px(&s, "Layer 1", 3, 3).a, px(&s, "Layer 1", 4, 4).a), (255, 0));

    ok(&mut s, "select", json!({"what": "part", "part": "Right", "mode": "add"}));
    assert_eq!(count(&s), 32);
    // past its edges, but not onto the other part
    ok(&mut s, "select", json!({"what": "part", "part": "Left", "by": 1}));
    assert!(picked(&s, 4, 0) && picked(&s, 0, 4) && !picked(&s, 4, 4) && !picked(&s, 5, 0));
    ok(&mut s, "select", json!({"what": "part", "part": ["*"]}));
    assert_eq!(count(&s), 32);
}

#[test]
fn a_face_takes_every_pixel_it_reaches_into_and_no_more() {
    // UVs between pixels, and a face that takes its color from one spot
    let part = (facing(0.0, 0.0), uv_rect(0.2, 0.25, 0.55, 0.5));
    let spot = (facing(3.0, 0.0), uv_rect(0.8, 0.8, 0.8, 0.8));
    let (_dir, path) = written(&glb(&[("Part", &[part]), ("Spot", &[spot])], None));
    let mut s = start(8, 8);
    ok(&mut s, "model", json!({"path": path}));
    ok(&mut s, "select", json!({"what": "part", "part": "Part"}));
    let m = s.state().selection.clone().unwrap();
    assert_eq!((m.bounds().x, m.bounds().y, m.bounds().w, m.bounds().h), (1, 2, 4, 2));
    ok(&mut s, "select", json!({"what": "part", "part": "Spot"}));
    let m = s.state().selection.clone().unwrap();
    assert_eq!((m.bounds().x, m.bounds().y, m.bounds().w, m.bounds().h), (6, 6, 1, 1));
}

/// A box from -1 to 1 whose sides take, in turn, the pixels of a texture six wide: front (+Z), right (+X), back,
/// left, top, bottom.
fn a_box() -> Vec<u8> {
    let sides: [[[f32; 3]; 4]; 6] = [
        [[-1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]],
        [[1.0, 1.0, 1.0], [1.0, 1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0]],
        [[1.0, 1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, -1.0], [1.0, -1.0, -1.0]],
        [[-1.0, 1.0, -1.0], [-1.0, 1.0, 1.0], [-1.0, -1.0, 1.0], [-1.0, -1.0, -1.0]],
        [[-1.0, 1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]],
        [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, -1.0, -1.0], [-1.0, -1.0, -1.0]],
    ];
    let quads: Vec<Quad> =
        sides.iter().enumerate().map(|(k, &c)| (c, uv_rect(k as f32 / 6.0, 0.0, (k + 1) as f32 / 6.0, 1.0))).collect();
    glb(&[("Box", &quads)], None)
}

/// Which of red, green and blue the pixel has any of.
fn hue(r: &Raster, x: i32, y: i32) -> (bool, bool, bool) {
    let c = r.get_pixel(x, y);
    (c.r > 60, c.g > 60, c.b > 60)
}

const RED: (bool, bool, bool) = (true, false, false);
const GREEN: (bool, bool, bool) = (false, true, false);
const BLUE: (bool, bool, bool) = (false, false, true);
const YELLOW: (bool, bool, bool) = (true, true, false);

fn view(s: &mut Session, more: Value) -> Raster {
    let mut args = json!({"view": "model", "size": 100, "background": "#000000"});
    args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    picture(&ok(s, "render", args))
}

#[test]
fn a_preview_shows_each_side_of_a_box_in_its_color() {
    let (_dir, path) = written(&a_box());
    let mut s = Session::default();
    let colors = ["#ff0000", "#00ff00", "#0000ff", "#ffff00", "#00ffff", "#ff00ff"];
    ok(&mut s, "new_document", json!({"size": [6, 1], "palette": colors}));
    ok(&mut s, "draw_pixels", json!({"rows": ["abcdef"]}));
    ok(&mut s, "model", json!({"path": path}));

    for (yaw, pitch, want) in [(0, 0, RED), (90, 0, GREEN), (180, 0, BLUE), (-90, 0, YELLOW)] {
        let r = view(&mut s, json!({"yaw": yaw, "pitch": pitch}));
        assert_eq!((r.width(), r.height()), (100, 100));
        assert_eq!(hue(&r, 50, 50), want, "yaw {yaw}");
        assert_eq!(hue(&r, 1, 1), (false, false, false));
    }
    assert_eq!(hue(&view(&mut s, json!({"yaw": 0, "pitch": 90})), 50, 50), (false, true, true), "the top");
    assert_eq!(hue(&view(&mut s, json!({"yaw": 0, "pitch": -90})), 50, 50), (true, false, true), "the bottom");
    // from between the front and +X: the front on the left, +X on the right
    let r = view(&mut s, json!({"yaw": 45, "pitch": 0}));
    assert_eq!((hue(&r, 35, 50), hue(&r, 65, 50)), (RED, GREEN));
    // from within the box: the near side is cut away, and the far wall is seen
    assert_eq!(hue(&view(&mut s, json!({"yaw": 0, "pitch": 0, "magnify": 20})), 50, 50), BLUE);

    assert!(err(&mut s, "render", json!({"yaw": 10})).contains("\"view\""));
    assert!(err(&mut s, "render", json!({"view": "model", "zoom": 2})).contains("magnify"));
    assert!(err(&mut s, "render", json!({"view": "model", "pitch": 120})).contains("-90"));
}

#[test]
fn a_preview_hides_what_is_behind_and_cuts_out_what_is_see_through() {
    // two squares one behind the other: the front one takes the left pixel, the far one the right
    let near = (facing(0.0, 0.5), uv_rect(0.0, 0.0, 0.5, 1.0));
    let far = (facing(0.0, -0.5), uv_rect(0.5, 0.0, 1.0, 1.0));
    // (the far one last in the file, so that only depth can keep it behind)
    let (_dir, path) = written(&glb(&[("Near", &[near]), ("Far", &[far])], None));
    let mut s = start(2, 1);
    ok(&mut s, "draw_pixels", json!({"rows": ["bc"]}));
    ok(&mut s, "model", json!({"path": path}));
    let front = json!({"yaw": 0, "pitch": 0});
    assert_eq!(hue(&view(&mut s, front.clone()), 50, 50), RED);
    assert_eq!(hue(&view(&mut s, json!({"yaw": 180, "pitch": 0})), 50, 50), GREEN);
    assert_eq!(hue(&view(&mut s, json!({"yaw": 0, "pitch": 0, "part": "Far"})), 50, 50), GREEN);
    // the near one unpainted: the far one shows through the hole
    ok(&mut s, "draw_pixels", json!({"rows": ["_."]}));
    assert_eq!(hue(&view(&mut s, front), 50, 50), GREEN);
}

#[test]
fn a_close_look_takes_faces_that_fall_off_the_picture() {
    // a wall of small squares, most of them past the edges of a close look, some by less than a pixel
    let squares: Vec<Quad> = (0..400)
        .map(|k| {
            let (x, y) = ((k % 20) as f32 / 10.0 - 1.0, (k / 20) as f32 / 10.0 - 1.0);
            ([[x, y + 0.1, 0.0], [x + 0.1, y + 0.1, 0.0], [x + 0.1, y, 0.0], [x, y, 0.0]], uv_rect(0.0, 0.0, 1.0, 1.0))
        })
        .collect();
    let (_dir, path) = written(&glb(&[("Wall", &squares)], None));
    let mut s = start(1, 1);
    ok(&mut s, "draw_pixels", json!({"rows": ["b"]}));
    ok(&mut s, "model", json!({"path": path}));
    for magnify in [1.5, 2.0, 3.0, 4.3, 7.7, 11.0] {
        for size in [64, 99, 100, 257] {
            let r = view(&mut s, json!({"yaw": 0, "pitch": 0, "magnify": magnify, "size": size}));
            assert_eq!(hue(&r, size / 2, size / 2), RED, "magnify {magnify}, size {size}");
        }
    }
}
