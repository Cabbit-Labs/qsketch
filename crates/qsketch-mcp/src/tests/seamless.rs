use super::*;

/// A picture with shapes that cross the canvas's edges.
fn busy(w: u32, h: u32) -> Session {
    let mut s = start(w, h);
    ok(&mut s, "fill", json!({"color": "#406080"}));
    ok(&mut s, "draw_shape", json!({"shape": "ellipse", "rect": [-5, -4, 12, 10], "fill": "b"}));
    ok(&mut s, "draw_shape", json!({"shape": "line", "points": [[0, 3], [31, 20]], "line": "c", "width": 3}));
    ok(&mut s, "draw_pixels", json!({"pixels": [[0, 12], [31, 13], [9, 0], [10, 23]], "color": "#ffffff"}));
    s
}

fn shown(s: &Session) -> Vec<u8> {
    s.state().layers[0].raster.to_rgba()
}

#[test]
fn a_wrapped_filter_of_a_tiling_picture_still_tiles() {
    let filters = [
        ("gaussian_blur", json!({"radius": 4})),
        // (reaches further than the canvas is wide)
        ("gaussian_blur", json!({"radius": 40})),
        ("box_blur", json!({"radius": 5})),
        ("motion_blur", json!({"angle": 30, "distance": 15})),
        ("median", json!({"radius": 2})),
        ("maximum", json!({"radius": 2})),
        ("sharpen_more", json!({})),
        ("unsharp_mask", json!({"radius": 3})),
        ("high_pass", json!({"radius": 3})),
        ("find_edges", json!({})),
        ("emboss", json!({"height": 3})),
        ("oil_paint", json!({"radius": 2})),
        ("fragment", json!({})),
        ("glow", json!({"radius": 4, "threshold": 0.3})),
        ("chromatic_aberration", json!({"radial": false, "amount": 5, "angle": 20})),
    ];
    let mut s = busy(32, 24);
    let shift = |s: &mut Session| {
        ok(s, "apply_filter", json!({"filter": "offset", "settings": {"dx": 16, "dy": 7}}));
    };
    let mut clamped = 0;
    for (id, settings) in filters {
        let call = json!({"filter": id, "settings": settings, "wrap": true});
        ok(&mut s, "history", json!({"action": "checkpoint", "name": "drawn"}));
        ok(&mut s, "apply_filter", call.clone());
        shift(&mut s);
        let filtered_first = shown(&s);
        ok(&mut s, "history", json!({"action": "restore", "name": "drawn"}));
        shift(&mut s);
        ok(&mut s, "apply_filter", call);
        assert_eq!(shown(&s), filtered_first, "{id} {settings}");
        // without it the edges show
        ok(&mut s, "history", json!({"action": "restore", "name": "drawn"}));
        shift(&mut s);
        ok(&mut s, "apply_filter", json!({"filter": id, "settings": settings}));
        clamped += usize::from(shown(&s) != filtered_first);
        ok(&mut s, "history", json!({"action": "restore", "name": "drawn"}));
    }
    assert!(clamped >= 13, "only {clamped} differ without wrap");
}

#[test]
fn wrap_goes_with_a_selection_and_outlines_go_round() {
    let mut s = busy(32, 24);
    let before = shown(&s);
    ok(&mut s, "select", json!({"what": "rect", "rect": [0, 0, 4, 24]}));
    ok(&mut s, "apply_filter", json!({"filter": "box_blur", "settings": {"radius": 2}, "wrap": true}));
    let after = shown(&s);
    for y in 0..24 {
        for x in 0..32 {
            let i = (y * 32 + x) * 4;
            assert!(x < 4 || before[i..i + 4] == after[i..i + 4], "({x}, {y}) is not selected and changed");
        }
    }
    // the right edge's white pixel is mixed into the left one's place
    assert_ne!(px(&s, "Layer 1", 0, 13), Rgba8::rgb(0x40, 0x60, 0x80));

    let mut s = start(8, 8);
    ok(&mut s, "draw_pixels", json!({"pixels": [[0, 3]], "color": "b"}));
    ok(&mut s, "apply_filter", json!({"filter": "pixel_outline", "settings": {"color": "d"}, "wrap": true}));
    let blue = Rgba8::rgb(0, 0, 255);
    assert_eq!((px(&s, "Layer 1", 7, 3), px(&s, "Layer 1", 1, 3)), (blue, blue));
}

#[test]
fn wrap_is_refused_where_it_means_nothing() {
    let mut s = busy(32, 24);
    for (id, why) in [
        ("hue_saturation", "neighbors"),
        ("add_noise", "no seam"),
        ("offset", "by itself"),
        ("twirl", "middle"),
        ("mosaic", "pattern"),
        ("chromatic_aberration", "radial"),
    ] {
        let said = err(&mut s, "apply_filter", json!({"filter": id, "wrap": true}));
        assert!(said.contains(why) && said.contains("leave out"), "{id}: {said}");
    }
    assert!(err(&mut s, "apply_filter", json!({"filter": "box_blur", "wrap": "yes"})).contains("true or false"));
}
