use super::*;

fn layer<'a>(s: &'a Session, name: &str) -> &'a qsketch_core::Layer {
    s.state().layers.iter().find(|l| l.name() == name).unwrap()
}

fn masked(s: &Session, x: i32, y: i32) -> u8 {
    layer(s, "Layer 1").mask.as_ref().unwrap().get(x, y)
}

/// The finished picture, as `export` flattens it.
fn seen(s: &Session, x: i32, y: i32) -> Rgba8 {
    qsketch_core::composite::flatten(s.state()).get_pixel(x, y)
}

const RED: Rgba8 = Rgba8::rgb(255, 0, 0);

#[test]
fn masks_are_made_changed_and_applied() {
    let mut s = start(8, 8);
    ok(&mut s, "fill", json!({"color": "b"}));
    ok(&mut s, "select", json!({"what": "rect", "rect": [0, 0, 4, 8]}));
    let said = ok(&mut s, "mask", json!({"action": "add"})).text;
    assert!(said.contains("from the selection") && said.contains("32 pixels shown"), "{said}");
    ok(&mut s, "select", json!({"what": "none"}));
    assert_eq!((seen(&s, 1, 1), seen(&s, 6, 1).a, px(&s, "Layer 1", 6, 1)), (RED, 0, RED));
    ok(&mut s, "mask", json!({"action": "invert"}));
    assert_eq!((seen(&s, 1, 1).a, seen(&s, 6, 1)), (0, RED));
    ok(&mut s, "mask", json!({"action": "off"}));
    assert_eq!(seen(&s, 1, 1), RED);
    assert!(ok(&mut s, "scene", json!({})).text.contains("has a mask, off"));
    assert!(err(&mut s, "mask", json!({"action": "apply"})).contains("\"on\" first"));
    assert!(err(&mut s, "mask", json!({"action": "off"})).contains("off already"));
    ok(&mut s, "mask", json!({"action": "on"}));
    ok(&mut s, "mask", json!({"action": "apply"}));
    assert!(layer(&s, "Layer 1").mask.is_none());
    assert_eq!((px(&s, "Layer 1", 1, 1).a, px(&s, "Layer 1", 6, 1)), (0, RED));
    ok(&mut s, "history", json!({"action": "undo"}));
    assert_eq!(px(&s, "Layer 1", 1, 1), RED);
    ok(&mut s, "mask", json!({"action": "remove"}));
    assert_eq!(seen(&s, 1, 1), RED);
    assert!(err(&mut s, "mask", json!({"action": "invert"})).contains("no mask"));
    assert!(err(&mut s, "mask", json!({"action": "add", "from": "selection"})).contains("nothing is selected"));

    // from another layer's lightness, what is see-through being black
    ok(&mut s, "add_layer", json!({"name": "noise"}));
    ok(&mut s, "draw_pixels", json!({"pixels": [[0, 0, "#ffffff"], [1, 0, "#808080"], [2, 0, "#000000"]]}));
    ok(&mut s, "set_layer", json!({"visible": false}));
    ok(&mut s, "mask", json!({"action": "add", "layer": "Layer 1", "source": "noise"}));
    assert_eq!([masked(&s, 0, 0), masked(&s, 1, 0), masked(&s, 2, 0), masked(&s, 3, 0)], [255, 128, 0, 0]);
    assert!(err(&mut s, "mask", json!({"action": "add", "source": "noise", "from": "show_all"})).contains("leave it"));
    assert!(err(&mut s, "mask", json!({"action": "remove", "from": "show_all"})).contains("add"));
}

#[test]
fn a_mask_is_painted_with_the_drawing_tools() {
    let mut s = start(8, 8);
    ok(&mut s, "fill", json!({"color": "b"}));
    ok(&mut s, "add_layer", json!({"name": "top"}));
    ok(&mut s, "set_layer", json!({"layers": "Layer 1", "active": true}));
    ok(&mut s, "mask", json!({"action": "add"}));
    // (a locked palette leaves the grays be)
    ok(&mut s, "set_palette", json!({"locked": true}));
    let (steps, names) = (s.doc.history.len(), s.layer_names());
    let call = json!({"action": "paint", "calls": [
        {"tool": "draw_shape", "arguments": {"shape": "rect", "rect": [0, 0, 4, 8], "fill": "#000000"}},
        {"tool": "draw_pixels", "arguments": {"pixels": [[5, 5, "#808080"], [6, 6, "transparent"]]}},
    ]});
    ok(&mut s, "mask", call);
    assert_eq!(s.doc.history.len(), steps + 1);
    assert_eq!((s.layer_names(), s.state().active, s.state().palette_lock), (names, 0, true));
    assert_eq!([masked(&s, 0, 0), masked(&s, 4, 0), masked(&s, 5, 5), masked(&s, 6, 6)], [0, 255, 128, 0]);
    assert_eq!((px(&s, "Layer 1", 0, 0), seen(&s, 0, 0).a, seen(&s, 4, 0)), (RED, 0, RED));
    // a filter works on it too, and the picture of it is grays
    ok(
        &mut s,
        "mask",
        json!({"action": "paint", "calls": [{"tool": "apply_filter", "arguments": {"filter": "box_blur", "settings": {"radius": 1}}}]}),
    );
    assert!((1..255).contains(&masked(&s, 4, 0)));
    let shown = ok(&mut s, "mask", json!({"action": "show"}));
    let seen_mask = picture(&shown);
    let middle = seen_mask.get_pixel(seen_mask.width() as i32 - 2, 2);
    assert_eq!(middle, Rgba8::WHITE);
    ok(&mut s, "history", json!({"action": "undo"}));
    assert_eq!(masked(&s, 4, 0), 255);

    // one bad call, and nothing was painted
    let bad = json!({"action": "paint", "calls": [
        {"tool": "fill", "arguments": {"color": "black"}},
        {"tool": "fill", "arguments": {"color": "black", "layers": "top"}},
    ]});
    assert!(err(&mut s, "mask", bad).contains("call 2 of 2"));
    let bad = json!({"action": "paint", "calls": [{"tool": "add_layer"}]});
    assert!(err(&mut s, "mask", bad).contains("does not work on a mask"));
    assert!(err(&mut s, "mask", json!({"action": "paint"})).contains("calls"));
    ok(&mut s, "set_layer", json!({"locked": true}));
    assert!(err(&mut s, "mask", json!({"action": "invert"})).contains("locked"));
}

#[test]
fn a_mask_on_a_group_or_an_animated_layer() {
    let mut s = start(8, 8);
    ok(&mut s, "add_layer", json!({"name": "folder", "group": true}));
    assert!(err(&mut s, "mask", json!({"action": "add"})).contains("normal"));
    ok(&mut s, "set_layer", json!({"blend": "normal"}));
    ok(&mut s, "mask", json!({"action": "add"}));
    assert!(err(&mut s, "mask", json!({"action": "apply"})).contains("group"));

    let mut s = start(8, 8);
    ok(&mut s, "fill", json!({"color": "b"}));
    ok(&mut s, "frames", json!({"action": "add"}));
    ok(&mut s, "fill", json!({"color": "c"}));
    ok(&mut s, "mask", json!({"action": "add", "from": "hide_all"}));
    ok(&mut s, "mask", json!({"action": "apply"}));
    for frame in [1, 2] {
        ok(&mut s, "frames", json!({"action": "show", "frame": frame}));
        assert_eq!(px(&s, "Layer 1", 2, 2).a, 0, "frame {frame}");
    }
}

#[test]
fn adjustment_layers_are_added_and_changed() {
    let mut s = start(8, 8);
    ok(&mut s, "fill", json!({"color": "b"}));
    ok(&mut s, "select", json!({"what": "rect", "rect": [0, 0, 4, 8]}));
    let call = json!({"adjustment": {"filter": "hue_saturation", "settings": {"hue": 120}}});
    let said = ok(&mut s, "add_layer", call).text;
    assert!(said.contains("with the selection as its mask"));
    assert!(said.contains("hue_saturation (hue 120)"), "{said}");
    ok(&mut s, "select", json!({"what": "none"}));
    let green = Rgba8::rgb(0, 255, 0);
    assert_eq!((seen(&s, 1, 1), seen(&s, 6, 1), px(&s, "Layer 1", 1, 1)), (green, RED, RED));
    let name = s.state().layers[1].name().to_string();
    assert!(name.starts_with("Hue/Saturation"), "{name}");
    // settings alone change it, the others staying
    ok(&mut s, "set_layer", json!({"layers": name, "adjustment": {"settings": {"saturation": -100}}}));
    let scene = ok(&mut s, "scene", json!({})).text;
    assert!(scene.contains("adjustment: hue_saturation (hue 120, saturation -100)"), "{scene}");
    assert_eq!(seen(&s, 1, 1), Rgba8::rgb(128, 128, 128));
    ok(&mut s, "set_layer", json!({"layers": name, "adjustment": {"filter": "black_white"}}));
    assert_eq!(seen(&s, 1, 1), Rgba8::rgb(76, 76, 76));
    ok(&mut s, "set_layer", json!({"layers": name, "opacity": 0, "locked": true}));
    assert_eq!(seen(&s, 1, 1), RED);
    let change = json!({"layers": name, "adjustment": {"filter": "posterize"}});
    assert!(err(&mut s, "set_layer", change).contains("locked"));
    ok(&mut s, "set_layer", json!({"layers": name, "locked": false, "adjustment": {"filter": "posterize"}}));

    let add = |s: &mut Session, adjustment: Value| err(s, "add_layer", json!({"adjustment": adjustment}));
    assert!(add(&mut s, json!({"filter": "gaussian_blur"})).contains("hue_saturation"));
    assert!(add(&mut s, json!({"settings": {"hue": 1}})).contains("filter"));
    assert!(add(&mut s, json!({"filter": "posterize", "settings": {"levels": 500}})).contains("2 to 64"));
    assert!(add(&mut s, json!({"filter": "black_white", "settings": {"x": 1}})).contains("no settings"));
    assert!(add(&mut s, json!({"filter": "levels", "amount": 1})).contains("no \"amount\""));
    assert!(err(&mut s, "add_layer", json!({"group": true, "adjustment": {"filter": "levels"}})).contains("group"));
    let change = json!({"layers": "Layer 1", "adjustment": {"filter": "levels"}});
    assert!(err(&mut s, "set_layer", change).contains("not an adjustment layer"));
    assert!(err(&mut s, "fill", json!({"color": "a"})).contains("adjustment layer"));
}

#[test]
fn effects_are_set_changed_in_part_and_taken_off() {
    let mut s = start(16, 16);
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [4, 4, 6, 6], "fill": "b"}));
    ok(&mut s, "set_layer", json!({"effects": {"stroke": {"color": "d", "size": 2}, "color_overlay": {"color": "c"}}}));
    let blue = Rgba8::rgb(0, 0, 255);
    assert_eq!((seen(&s, 3, 6), seen(&s, 5, 5), px(&s, "Layer 1", 5, 5)), (blue, Rgba8::rgb(0, 255, 0), RED));
    // only what is given changes
    ok(&mut s, "set_layer", json!({"effects": {"stroke": {"size": 4}, "color_overlay": false}}));
    assert_eq!((seen(&s, 2, 6), seen(&s, 5, 5)), (blue, RED));
    let scene = ok(&mut s, "scene", json!({})).text;
    assert!(scene.contains("effects: stroke (color #0000ff, size 4)"), "{scene}");
    let shadow = json!({"drop_shadow": {"angle": 180, "distance": 4, "size": 0, "opacity": 1}, "stroke": false});
    ok(&mut s, "set_layer", json!({"effects": shadow}));
    assert_eq!((seen(&s, 13, 6), seen(&s, 2, 6).a), (Rgba8::BLACK, 0));
    ok(&mut s, "set_layer", json!({"effects": false}));
    assert!(layer(&s, "Layer 1").props.style.is_off());
    ok(&mut s, "set_layer", json!({"effects": {"outer_glow": true, "inner_glow": true}}));
    assert!(seen(&s, 2, 6).a > 0);

    let wrong = |s: &mut Session, effects: Value| err(s, "set_layer", json!({"effects": effects}));
    assert!(wrong(&mut s, json!({"shadow": true})).contains("drop_shadow"));
    assert!(wrong(&mut s, json!({"stroke": {"width": 2}})).contains("size"));
    assert!(wrong(&mut s, json!({"stroke": {"size": 80}})).contains("0 to 50"));
    assert!(wrong(&mut s, json!({"stroke": {"position": "middle"}})).contains("center"));
    assert!(wrong(&mut s, json!({"inner_glow": {"spread": 0.5}})).contains("no \"spread\""));
    assert!(wrong(&mut s, json!({"drop_shadow": {"opacity": 75}})).contains("0 to 1"));
    assert!(wrong(&mut s, json!({"stroke": {"color": "#00000080"}})).contains("opacity"));
    assert!(wrong(&mut s, json!({})).contains("drop_shadow"));
    assert!(wrong(&mut s, json!(true)).contains("false"));
    ok(&mut s, "add_layer", json!({"group": true}));
    assert!(wrong(&mut s, json!({"stroke": true})).contains("no pixels"));
}

/// Masks, effects and adjustments show in `render` and `export`, of one layer too, and a `.qsk` keeps them.
#[test]
fn looks_are_rendered_exported_and_saved() {
    let mut s = start(16, 16);
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [2, 2, 8, 8], "fill": "b"}));
    ok(&mut s, "set_layer", json!({"effects": {"stroke": {"color": "d", "size": 2}}}));
    ok(&mut s, "mask", json!({"action": "add"}));
    ok(
        &mut s,
        "mask",
        json!({"action": "paint", "calls": [{"tool": "draw_shape", "arguments": {"shape": "rect", "rect": [6, 0, 10, 16], "fill": "black"}}]}),
    );
    let dir = std::env::temp_dir().join(format!("qsk-looks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exported = |s: &mut Session, name: &str, more: Value| {
        let path = dir.join(name);
        let mut call = json!({"path": path, "overwrite": true});
        call.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ok(s, "export", call);
        image_io::import(&path).unwrap()
    };
    let rendered = |s: &mut Session, more: Value| {
        let mut call = json!({"zoom": 1, "background": "#ffffff"});
        call.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        picture(&ok(s, "render", call))
    };
    let blue = Rgba8::rgb(0, 0, 255);
    // one layer alone: the stroke follows the masked shape, and the masked part is not there
    for more in [json!({}), json!({"layer": "Layer 1"})] {
        for p in [rendered(&mut s, more.clone()), exported(&mut s, "one.png", more.clone())] {
            assert_eq!(p.get_pixel(3, 3), RED, "{more}");
            assert_eq!(p.get_pixel(6, 3), blue, "{more}");
            assert!(p.get_pixel(12, 3) == Rgba8::WHITE || p.get_pixel(12, 3).a == 0, "{more}");
        }
    }
    ok(&mut s, "add_layer", json!({"adjustment": {"filter": "hue_saturation", "settings": {"hue": 120}}}));
    let green = Rgba8::rgb(0, 255, 0);
    assert_eq!(rendered(&mut s, json!({})).get_pixel(3, 3), green);
    assert_eq!(exported(&mut s, "all.png", json!({})).get_pixel(3, 3), green);
    // (the adjustment is not the one layer asked for)
    assert_eq!(rendered(&mut s, json!({"layer": "Layer 1"})).get_pixel(3, 3), RED);

    let before = exported(&mut s, "before.png", json!({})).to_rgba();
    let props: Vec<_> = s.state().layers.iter().map(|l| (l.props.clone(), l.mask.clone())).collect();
    let file = dir.join("looks.qsk");
    ok(&mut s, "save_document", json!({"path": file}));
    ok(&mut s, "open_document", json!({"path": file}));
    assert_eq!(exported(&mut s, "after.png", json!({})).to_rgba(), before);
    for (l, (p, m)) in s.state().layers.iter().zip(props) {
        assert_eq!((&l.props.style, &l.props.adjustment), (&p.style, &p.adjustment));
        assert_eq!(l.mask.as_ref().map(|m| m.data()), m.as_ref().map(|m| m.data()));
    }
    std::fs::remove_dir_all(dir).unwrap();
}
