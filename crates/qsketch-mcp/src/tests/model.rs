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
