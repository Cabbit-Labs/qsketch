//! `stroke`, and `draw_shape` with `smooth`.

use qsketch_core::BrushSettings;

use super::*;

/// The pixels of `layer` that are not see-through.
fn inked(s: &Session, layer: &str) -> BTreeSet<(i32, i32)> {
    let c = s.state().rect();
    c.iter().filter(|&(x, y)| px(s, layer, x, y).a > 0).collect()
}

fn alphas(s: &Session) -> Vec<u8> {
    let c = s.state().rect();
    c.iter().map(|(x, y)| px(s, "Layer 1", x, y).a).collect()
}

#[test]
fn a_hard_one_pixel_stroke_lands_where_draw_shape_puts_it() {
    for points in [
        json!([[2, 3], [12, 3]]),
        json!([[3, 2], [3, 12]]),
        json!([[1, 1], [11, 11]]),
        json!([[1, 2], [13, 7]]),
        json!([[12, 1], [2, 1], [2, 9], [8, 9]]),
    ] {
        let mut s = start(16, 16);
        let mut h = start(16, 16);
        ok(&mut s, "stroke", json!({"points": points, "brush": "Pixel", "color": "a", "straight": true}));
        let kind = if points.as_array().unwrap().len() == 2 { "line" } else { "polyline" };
        ok(&mut h, "draw_shape", json!({"shape": kind, "points": points, "line": "a"}));
        let (a, b) = (inked(&s, "Layer 1"), inked(&h, "Layer 1"));
        // (the two walk a slope in their own ways: the ends and the count agree, and straight and diagonal ones wholly)
        if points == json!([[1, 2], [13, 7]]) {
            assert!(a.len() == b.len() && a.contains(&(1, 2)) && a.contains(&(13, 7)), "{a:?} {b:?}");
        } else if kind == "line" {
            assert_eq!(a, b, "{points}");
        } else {
            // (the pixel brush drops the doubled corners)
            assert!(a.is_subset(&b) && b.len() - a.len() <= 2, "{points}: {a:?} {b:?}");
        }
    }
    // one point is a dab, on the pixel it names, or nearest to
    let mut s = start(8, 8);
    ok(&mut s, "stroke", json!({"points": [[2.4, 4.6]], "brush": "pixel", "color": "a"}));
    assert_eq!(inked(&s, "Layer 1"), BTreeSet::from([(2, 5)]));
}

#[test]
fn a_soft_stroke_is_centered_on_its_points_and_curves_through_them() {
    let mut s = start(40, 40);
    let line = json!({"points": [[5, 20], [35, 20]], "color": "#ff0000", "size": 9, "flow": 1});
    ok(&mut s, "stroke", line);
    for d in 1..=6 {
        assert_eq!(px(&s, "Layer 1", 20, 20 - d), px(&s, "Layer 1", 20, 20 + d), "{d} above and below");
    }
    assert_eq!(px(&s, "Layer 1", 20, 20), Rgba8::rgb(255, 0, 0));
    let rim = px(&s, "Layer 1", 20, 16);
    assert!(rim.a > 0 && rim.a < 255 && (rim.r, rim.g, rim.b) == (255, 0, 0), "{rim:?}");
    assert_eq!(s.doc.history.len(), 2);
    let bent = json!([[4, 30], [20, 10], [36, 30]]);
    let mut s = start(40, 40);
    let mut t = start(40, 40);
    ok(&mut s, "stroke", json!({"points": bent, "color": "a", "size": 3, "flow": 1}));
    ok(&mut t, "stroke", json!({"points": bent, "color": "a", "size": 3, "flow": 1, "straight": true}));
    assert!(px(&s, "Layer 1", 20, 10).a > 200 && px(&t, "Layer 1", 20, 10).a > 0);
    // half way along the first leg the curve bows out from the straight line
    assert!(px(&t, "Layer 1", 12, 20).a == 255 && px(&s, "Layer 1", 12, 20).a == 0);
}

#[test]
fn pressure_and_taper_thin_a_stroke() {
    let tall = |s: &Session, x: i32| (0..30).filter(|&y| px(s, "Layer 1", x, y).a > 127).count();
    for brush in ["Hard Round", "Marker", "Pixel"] {
        let mut s = start(60, 30);
        let tail = json!({"points": [[5, 15], [55, 15]], "brush": brush, "color": "a", "size": 12, "opacity": 1, "taper": [0, 0.8]});
        ok(&mut s, "stroke", tail);
        assert!(
            tall(&s, 8) >= 10 && tall(&s, 35) < tall(&s, 8) && tall(&s, 52) <= 4,
            "{brush}: {} {} {}",
            tall(&s, 8),
            tall(&s, 35),
            tall(&s, 52)
        );
        let mut s = start(60, 30);
        let swell = json!({"points": [[5, 15, 0.2], [30, 15, 1], [55, 15, 0.2]], "brush": brush, "color": "a", "size": 12, "opacity": 1});
        ok(&mut s, "stroke", swell);
        assert!(tall(&s, 30) > tall(&s, 8) + 3 && tall(&s, 30) > tall(&s, 52) + 3, "{brush}");
    }
    // along a curve the pressure still goes from point to point
    let mut s = start(60, 30);
    let bent = json!({"points": [[5, 20, 1], [30, 8, 1], [55, 20, 0.1]], "color": "a", "size": 10, "flow": 1});
    ok(&mut s, "stroke", bent);
    assert!(tall(&s, 8) >= 9 && tall(&s, 53) <= 4, "{} {}", tall(&s, 8), tall(&s, 53));
}

#[test]
fn the_same_seed_paints_the_same_picture() {
    let paint = |seed: u32, brush: &str| {
        let mut s = start(96, 64);
        let args = json!({"points": [[10, 30], [80, 34]], "brush": brush, "color": "b", "size": 24, "scatter": 0.6, "seed": seed});
        ok(&mut s, "stroke", args);
        alphas(&s)
    };
    for brush in ["Spatter", "Chalk", "Dry Bristle", "Scatter Leaves"] {
        assert_eq!(paint(7, brush), paint(7, brush), "{brush}");
        assert_ne!(paint(7, brush), paint(8, brush), "{brush}");
    }
    // two paths alike in one call do not scatter alike
    let mut s = start(96, 64);
    let path = json!([[10, 30], [80, 34]]);
    ok(&mut s, "stroke", json!({"strokes": [path], "brush": "Spatter", "color": "b", "size": 24}));
    let once = alphas(&s);
    let mut s = start(96, 64);
    ok(&mut s, "stroke", json!({"strokes": [path, path], "brush": "Spatter", "color": "b", "size": 24}));
    assert_ne!(once, alphas(&s));
    assert_eq!(s.doc.history.len(), 2, "one step for all of them");
}

#[test]
fn every_brush_and_mode_works() {
    for brush in BrushSettings::presets() {
        let mut s = start(64, 64);
        ok(&mut s, "stroke", json!({"points": [[10, 10], [54, 54]], "brush": brush.name, "color": "b"}));
        assert!(!inked(&s, "Layer 1").is_empty(), "{}", brush.name);
    }
    let mut s = start(32, 16);
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [0, 0, 16, 16], "fill": "b"}));
    ok(&mut s, "stroke", json!({"points": [[8, 8], [28, 8]], "mode": "smudge", "size": 8, "opacity": 0.9}));
    assert!(px(&s, "Layer 1", 20, 8).a > 0, "the red is dragged out");
    ok(&mut s, "stroke", json!({"points": [[16, 0], [16, 15]], "mode": "blur", "size": 9, "flow": 1}));
    assert!(px(&s, "Layer 1", 16, 1).a > 0 && px(&s, "Layer 1", 15, 1).a < 255);
    let said = ok(&mut s, "stroke", json!({"points": [[4, 4]], "mode": "erase", "size": 5, "flow": 1})).text;
    assert!(said.starts_with("Erased 1 stroke"), "{said}");
    assert_eq!(px(&s, "Layer 1", 4, 4).a, 0);
}

#[test]
fn a_stroke_keeps_to_the_selection_and_the_locks_and_mirrors() {
    let mut s = start(20, 20);
    ok(&mut s, "select", json!({"what": "rect", "rect": [0, 0, 10, 20]}));
    ok(&mut s, "stroke", json!({"points": [[2, 5], [18, 5]], "color": "a", "size": 3}));
    assert!(inked(&s, "Layer 1").iter().all(|p| p.0 < 10) && px(&s, "Layer 1", 5, 5).a == 255);
    let said = ok(&mut s, "stroke", json!({"points": [[14, 5], [18, 5]], "color": "a", "size": 3})).text;
    assert!(said.contains("no pixel changed"), "{said}");
    ok(&mut s, "select", json!({"what": "none"}));
    ok(&mut s, "set_layer", json!({"alpha_locked": true}));
    let before = inked(&s, "Layer 1");
    ok(&mut s, "stroke", json!({"points": [[5, 0], [5, 19]], "color": "b", "size": 7}));
    assert_eq!(inked(&s, "Layer 1"), before);
    assert_eq!(px(&s, "Layer 1", 5, 5), Rgba8::rgb(255, 0, 0));
    assert!(err(&mut s, "stroke", json!({"points": [[5, 5]], "mode": "erase"})).contains("alpha_locked"));
    // mirrored, to the pixel, with brushes of odd and even size
    for (brush, size) in [("Pixel", 1), ("Pixel", 2), ("Pixel", 5), ("Hard Round", 7), ("Flat Marker", 9)] {
        let mut s = start(31, 24);
        let args =
            json!({"points": [[3, 4], [9, 6], [11, 10]], "brush": brush, "size": size, "color": "a", "mirror": "both"});
        ok(&mut s, "stroke", args);
        let c = s.state().rect();
        for (x, y) in c.iter() {
            let near = |a: u8, b: u8| a.abs_diff(b) <= 3;
            let here = px(&s, "Layer 1", x, y).a;
            assert!(near(here, px(&s, "Layer 1", 30 - x, y).a), "{brush} {size} at {x}, {y}");
            assert!(near(here, px(&s, "Layer 1", x, 23 - y).a), "{brush} {size} at {x}, {y}");
        }
    }
    // a path that is its own mirror image is not painted twice
    let mut a = start(21, 9);
    let mut b = start(21, 9);
    let across = json!({"points": [[4, 4], [16, 4]], "color": "a", "size": 5, "opacity": 0.5});
    ok(&mut a, "stroke", across.clone());
    let mut twice = across;
    twice["mirror"] = json!("x");
    ok(&mut b, "stroke", twice);
    assert_eq!(alphas(&a), alphas(&b));
}

#[test]
fn a_stroke_reaches_layers_and_frames() {
    let mut s = start(16, 16);
    ok(&mut s, "add_layer", json!({"name": "ink"}));
    ok(&mut s, "frames", json!({"action": "add", "count": 1}));
    let args = json!({"points": [[2, 2], [12, 12]], "color": "a", "brush": "Pixel", "layers": "*", "frame": "all"});
    ok(&mut s, "stroke", args);
    for f in 1..=2 {
        ok(&mut s, "frames", json!({"action": "show", "frame": f}));
        assert_eq!(px(&s, "ink", 7, 7).a, 255);
        assert_eq!(px(&s, "Layer 1", 7, 7).a, 255);
    }
}

#[test]
fn a_wrong_stroke_says_what_would_be_right() {
    let mut s = start(8, 8);
    let line = |more: Value| {
        let mut args = json!({"points": [[1, 1], [5, 5]], "color": "a"});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    for (args, says) in [
        (json!({"color": "a"}), "\"strokes\""),
        (line(json!({"strokes": [[[1, 1]]]})), "one of the two"),
        (json!({"points": [[1, 1]]}), "\"color\""),
        (json!({"points": [], "color": "a"}), "[x, y]"),
        (json!({"points": [[1, 1, 2]], "color": "a"}), "pressure 0 to 1"),
        (json!({"strokes": [[[1, 1]], [[1]]], "color": "a"}), "path 2"),
        (json!({"points": [[1, 1]], "color": "transparent"}), "erase"),
        (line(json!({"mode": "erase"})), "takes no \"color\""),
        (line(json!({"mode": "clone"})), "smudge"),
        (line(json!({"brush": "Crayon"})), "Soft Round"),
        (line(json!({"size": 0})), "from 1 to 2000"),
        (line(json!({"opacity": 50})), "from 0 to 1"),
        (line(json!({"taper": [1]})), "[start, end]"),
        (line(json!({"taper": "soft"})), "[start, end]"),
        (line(json!({"seed": 1.5})), "whole number"),
        (json!({"points": [[40, 40], [50, 40]], "color": "a"}), "outside the canvas"),
        (line(json!({"layers": "ink"})), "\"Layer 1\""),
        (line(json!({"frame": 3})), "1 frame"),
    ] {
        let said = err(&mut s, "stroke", args.clone());
        assert!(said.contains(says), "{args}: {said}");
    }
}

#[test]
fn a_smooth_shape_on_whole_pixels_is_the_hard_one() {
    for shape in [
        json!({"shape": "rect", "rect": [2, 3, 9, 6], "fill": "b"}),
        json!({"shape": "rect", "rect": [2, 3, 9, 6], "line": "b", "width": 2}),
        json!({"shape": "line", "points": [[2, 3], [12, 3]], "line": "a"}),
        json!({"shape": "polygon", "points": [[2, 2], [12, 2], [12, 12], [2, 12]], "line": "a", "fill": "a"}),
    ] {
        let (mut hard, mut soft) = (start(16, 16), start(16, 16));
        ok(&mut hard, "draw_shape", shape.clone());
        let mut args = shape.clone();
        args["smooth"] = json!(true);
        ok(&mut soft, "draw_shape", args);
        assert_eq!(alphas(&hard), alphas(&soft), "{shape}");
    }
}

#[test]
fn a_smooth_shape_covers_pixels_in_part() {
    let mut s = start(40, 40);
    let dot = json!({"shape": "ellipse", "rect": [4.5, 4, 20, 20], "fill": "b", "smooth": true});
    ok(&mut s, "draw_shape", dot);
    assert_eq!(px(&s, "Layer 1", 14, 14), Rgba8::rgb(255, 0, 0));
    let soft = inked(&s, "Layer 1").iter().filter(|p| px(&s, "Layer 1", p.0, p.1).a < 255).count();
    assert!(soft > 30, "{soft}");
    // no dark fringe: every covered pixel is the color itself, more or less see-through
    assert!(inked(&s, "Layer 1").iter().all(|&(x, y)| {
        let c = px(&s, "Layer 1", x, y);
        (c.r, c.g, c.b) == (255, 0, 0)
    }));
    let mut s = start(40, 40);
    let tail = json!({"shape": "curve", "points": [[3.5, 20], [20, 8.25], [36, 20]], "line": "c", "width": 6.5, "end_width": 0.5, "smooth": true});
    ok(&mut s, "draw_shape", tail);
    assert_eq!(px(&s, "Layer 1", 20, 8).a, 255);
    assert!(px(&s, "Layer 1", 36, 20).a < 140);
    let mut s = start(20, 20);
    ok(
        &mut s,
        "draw_shape",
        json!({"shape": "rect", "rect": [2, 2, 10, 10], "line": "a", "width": 0.5, "smooth": true}),
    );
    assert!((126..=129).contains(&px(&s, "Layer 1", 2, 6).a) && px(&s, "Layer 1", 6, 6).a == 0);
}

#[test]
fn soft_edges_blend_with_what_is_there() {
    let mut s = start(8, 4);
    // over an opaque pixel, and over a see-through one that still has a color of its own
    ok(&mut s, "draw_pixels", json!({"pixels": [[1, 1, "#0000ff"]]}));
    let half = json!({"shape": "rect", "rect": [0.5, 1, 4, 1], "fill": "#ff0000", "smooth": true});
    ok(&mut s, "draw_shape", half.clone());
    let mixed = px(&s, "Layer 1", 4, 1);
    assert!((mixed.r, mixed.g, mixed.b) == (255, 0, 0) && (127..=129).contains(&mixed.a), "{mixed:?}");
    assert_eq!(px(&s, "Layer 1", 0, 1), Rgba8::new(255, 0, 0, 128));
    let over = px(&s, "Layer 1", 1, 1);
    assert_eq!(over, Rgba8::rgb(255, 0, 0));
    ok(&mut s, "draw_pixels", json!({"pixels": [[4, 1, "#0000ff"]]}));
    ok(&mut s, "draw_shape", half);
    let edge = px(&s, "Layer 1", 4, 1);
    assert!(edge.a == 255 && edge.r.abs_diff(128) <= 1 && edge.b.abs_diff(127) <= 1, "{edge:?}");
    // see-through rubs out by as much as it covers
    let rub = json!({"shape": "rect", "rect": [0.5, 1, 2, 1], "fill": "transparent", "smooth": true});
    ok(&mut s, "draw_shape", rub);
    let part = px(&s, "Layer 1", 2, 1);
    assert!((126..=129).contains(&part.a) && part.r == 255, "{part:?}");
    assert_eq!(px(&s, "Layer 1", 1, 1).a, 0);
    // locked transparency: only what is there takes color, and only as far as it is covered
    let mut s = start(8, 4);
    ok(&mut s, "draw_pixels", json!({"pixels": [[4, 1, "#0000ff80"]]}));
    ok(&mut s, "set_layer", json!({"alpha_locked": true}));
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [0.5, 1, 4, 1], "fill": "b", "smooth": true}));
    assert_eq!(inked(&s, "Layer 1"), BTreeSet::from([(4, 1)]));
    let kept = px(&s, "Layer 1", 4, 1);
    assert!(kept.a == 128 && kept.r.abs_diff(128) <= 1, "{kept:?}");
    // and the selection holds it in
    let mut s = start(8, 4);
    ok(&mut s, "select", json!({"what": "rect", "rect": [0, 0, 2, 4]}));
    ok(
        &mut s,
        "draw_shape",
        json!({"shape": "rect", "rect": [0, 0, 8, 4], "fill": "b", "smooth": true, "mirror": "x"}),
    );
    assert_eq!(inked(&s, "Layer 1").len(), 8);
}

#[test]
fn a_wrong_smooth_shape_says_what_would_be_right() {
    let mut s = start(8, 8);
    for (args, says) in [
        (json!({"shape": "line", "points": [[0, 0], [3, 3]], "fill": "a"}), "inside"),
        (json!({"shape": "line", "points": [[0, 0]], "line": "a"}), "two points"),
        (json!({"shape": "rect", "line": "a"}), "[x, y, width, height]"),
        (json!({"shape": "rect", "rect": [0, 0, 0, 4], "fill": "a"}), "above 0"),
        (json!({"shape": "line", "points": [[0, 0], [3, 3]], "line": "a", "width": 0}), "above 0"),
        (json!({"shape": "line", "points": [[0, 0], [3, 3]], "line": "a", "end_width": 2}), "curve"),
        (json!({"shape": "line", "points": [[20, 20], [30, 30]], "line": "a"}), "outside"),
    ] {
        let mut args = args;
        args["smooth"] = json!(true);
        let said = err(&mut s, "draw_shape", args.clone());
        assert!(said.contains(says), "{args}: {said}");
    }
    // without it, fractions are refused as they were
    let thin = json!({"shape": "line", "points": [[0.5, 0], [3, 3]], "line": "a"});
    assert!(err(&mut s, "draw_shape", thin).contains("whole numbers"));
    let wide = json!({"shape": "line", "points": [[0, 0], [3, 3]], "line": "a", "width": 1.5});
    assert!(err(&mut s, "draw_shape", wide).contains("whole number from 1 to 1024"));
}
