use super::*;

/// The pixels of `layer` within `[x, y, w, h]` that are not see-through.
fn marked(s: &Session, layer: &str, [x, y, w, h]: [i32; 4]) -> usize {
    (y..y + h).flat_map(|j| (x..x + w).map(move |i| (i, j))).filter(|&(i, j)| px(s, layer, i, j).a > 0).count()
}

fn all(s: &Session) -> Vec<u8> {
    s.state().layers.iter().flat_map(|l| l.raster.to_rgba()).collect()
}

#[test]
fn the_same_seed_scatters_the_same_and_another_does_not() {
    let paint = |seed: u32| {
        let mut s = start(96, 96);
        let coats = json!([{"color": "a", "shift": [-1, -1]}, {"color": "b"}, {"color": "c", "scale": 0.5}]);
        ok(&mut s, "scatter", json!({"coats": coats, "toward": "edges", "seed": seed}));
        ok(&mut s, "scatter", json!({"marks": "scratches", "colors": ["a", "d"], "seed": seed}));
        ok(
            &mut s,
            "scatter",
            json!({"marks": "dashes", "path": [[4, 40], [50, 60], [90, 40]], "curve": true, "colors": "c", "seed": seed}),
        );
        ok(&mut s, "ragged_edge", json!({"side": "edges", "color": "d", "seed": seed}));
        all(&s)
    };
    assert_eq!(paint(7), paint(7));
    assert_ne!(paint(7), paint(8));
}

#[test]
fn marks_gather_toward_the_sides_that_are_named_and_the_rim_of_a_shape() {
    let mut s = start(200, 200);
    ok(&mut s, "scatter", json!({"colors": "b", "toward": "left", "falloff": 20, "count": 300}));
    let (near, far) = (marked(&s, "Layer 1", [0, 0, 50, 200]), marked(&s, "Layer 1", [150, 0, 50, 200]));
    assert!(near > 12 * far.max(1), "{near} {far}");

    // a disc: its rim has far more marks than its middle, and none fall outside it
    let mut s = start(200, 200);
    ok(&mut s, "draw_shape", json!({"shape": "ellipse", "rect": [20, 20, 160, 160], "fill": "a"}));
    ok(&mut s, "add_layer", json!({"name": "wear"}));
    ok(&mut s, "scatter", json!({"colors": "b", "within": "below", "toward": "rim", "falloff": 8, "count": 400}));
    let (mut rim, mut middle) = ((0, 0), (0, 0));
    for y in 0..200 {
        for x in 0..200 {
            let out = (x as f32 - 99.5).hypot(y as f32 - 99.5);
            let worn = px(&s, "wear", x, y).a > 0;
            assert!(!worn || px(&s, "Layer 1", x, y).a > 0, "({x}, {y}) is outside the disc");
            let of = if out > 64.0 && out <= 80.0 {
                &mut rim
            } else if out < 40.0 {
                &mut middle
            } else {
                continue;
            };
            of.0 += usize::from(worn);
            of.1 += 1;
        }
    }
    let share = |p: (usize, usize)| p.0 as f32 / p.1 as f32;
    assert!(share(rim) > 8.0 * share(middle).max(0.001), "{} {}", share(rim), share(middle));
}

#[test]
fn a_region_the_selection_and_the_layers_locks_hold() {
    let mut s = start(64, 64);
    ok(&mut s, "scatter", json!({"colors": "b", "region": [8, 8, 20, 20], "density": 200, "size": 8}));
    assert_eq!(marked(&s, "Layer 1", [0, 0, 64, 64]), marked(&s, "Layer 1", [8, 8, 20, 20]));
    assert!(marked(&s, "Layer 1", [8, 8, 20, 20]) > 100);

    let mut s = start(64, 64);
    ok(&mut s, "select", json!({"what": "rect", "rect": [30, 0, 34, 64]}));
    ok(&mut s, "scatter", json!({"colors": "b", "density": 100}));
    ok(&mut s, "ragged_edge", json!({"side": "edges", "color": "c", "depth": 6}));
    assert_eq!(marked(&s, "Layer 1", [0, 0, 30, 64]), 0);
    assert!(marked(&s, "Layer 1", [30, 0, 34, 64]) > 200);

    // locked transparency: only what is there is recolored, and nothing can be cut
    let mut s = start(64, 64);
    ok(&mut s, "draw_shape", json!({"shape": "rect", "rect": [0, 0, 32, 64], "fill": "a"}));
    ok(&mut s, "set_layer", json!({"alpha_locked": true}));
    ok(&mut s, "scatter", json!({"colors": "b", "density": 100}));
    assert_eq!(marked(&s, "Layer 1", [0, 0, 64, 64]), 32 * 64);
    assert!((0..64).any(|y| px(&s, "Layer 1", 16, y) != Rgba8::BLACK));
    let cut = json!({"side": "left", "color": "transparent"});
    assert!(err(&mut s, "ragged_edge", cut).contains("transparency locked"));
    ok(&mut s, "set_layer", json!({"alpha_locked": false, "locked": true}));
    assert!(err(&mut s, "scatter", json!({"colors": "b"})).contains("is locked"));
}

#[test]
fn a_torn_edge_cuts_away_as_deep_as_it_is_told() {
    let mut s = start(100, 100);
    ok(&mut s, "fill", json!({"color": "a"}));
    ok(
        &mut s,
        "ragged_edge",
        json!({"side": "bottom", "color": "transparent", "depth": [4, 12], "tears": [[0.5, 50, 16]]}),
    );
    let depth = |s: &Session, x: i32| (0..100).filter(|&y| px(s, "Layer 1", x, y).a < 128).count();
    let ends: Vec<usize> = (0..30).chain(70..100).map(|x| depth(&s, x)).collect();
    assert!(ends.iter().all(|d| (2..=16).contains(d)), "{ends:?}");
    assert!(ends.iter().max() > ends.iter().min(), "the edge wanders");
    assert!(depth(&s, 50) > 35, "{}", depth(&s, 50));
    assert_eq!(marked(&s, "Layer 1", [0, 0, 100, 45]), 4500);
}

#[test]
fn a_strip_along_a_path_lies_on_the_side_that_is_named() {
    let mut s = start(60, 60);
    let strip = json!({"path": [[10, 30], [50, 30]], "inward": [30, 50], "color": "b", "depth": 6, "smooth": false});
    ok(&mut s, "ragged_edge", strip);
    assert_eq!(marked(&s, "Layer 1", [0, 0, 60, 29]), 0);
    assert!(marked(&s, "Layer 1", [10, 31, 40, 4]) > 150);
    assert_eq!(marked(&s, "Layer 1", [0, 40, 60, 20]), 0);
}

#[test]
fn a_strip_round_corners_leaves_no_holes_in_them() {
    let mut s = start(120, 120);
    let square = json!([[20, 20], [100, 20], [100, 100], [20, 100], [20, 20]]);
    ok(&mut s, "ragged_edge", json!({"path": square, "inward": [60, 60], "color": "b", "depth": 18}));
    // the band from the path to well short of the strip's depth is whole, the corners too
    let holes: Vec<(i32, i32)> = (20..=100)
        .flat_map(|y| (20..=100).map(move |x| (x, y)))
        .filter(|&(x, y)| (x - 20).min(100 - x).min(y - 20).min(100 - y) < 9 && px(&s, "Layer 1", x, y).a < 255)
        .collect();
    assert!(holes.is_empty(), "{holes:?}");
}

#[test]
fn hard_marks_are_whole_pixels_and_stamps_copy_a_piece() {
    let mut s = start(64, 64);
    ok(&mut s, "scatter", json!({"colors": "b", "smooth": false, "density": 80}));
    ok(&mut s, "scatter", json!({"marks": "scratches", "colors": "c", "smooth": false}));
    assert!(s.state().layers[0].raster.to_rgba().chunks(4).all(|p| p[3] == 0 || p[3] == 255));

    ok(&mut s, "add_layer", json!({"name": "tuft"}));
    ok(&mut s, "draw_pixels", json!({"rows": ["b.c", ".b."]}));
    ok(&mut s, "add_layer", json!({"name": "grass"}));
    let stamps = json!({"marks": "stamps", "from": "tuft", "count": 5, "smooth": false, "region": [8, 8, 48, 48]});
    ok(&mut s, "scatter", stamps);
    let of = |c: Rgba8| s.state().layers[2].raster.to_rgba().chunks(4).filter(|p| *p == c.to_array()).count();
    let (red, green) = (of(Rgba8::rgb(255, 0, 0)), of(Rgba8::rgb(0, 255, 0)));
    assert!(green > 0 && green <= 5 && red >= green, "{red} {green}");
}

#[test]
fn it_draws_in_every_frame_named_as_one_step() {
    let mut s = start(32, 32);
    ok(&mut s, "frames", json!({"action": "add", "copy": false}));
    let steps = s.doc.history.len();
    ok(&mut s, "scatter", json!({"colors": "b", "density": 100, "frame": "all"}));
    assert_eq!(s.doc.history.len(), steps + 1);
    for f in 0..2 {
        s.doc.state_mut().set_frame(f);
        assert!(marked(&s, "Layer 1", [0, 0, 32, 32]) > 0, "frame {f}");
    }
}

#[test]
fn wrong_arguments_say_what_would_be_right() {
    let mut s = start(32, 32);
    let mut said = |tool: &str, args: Value, part: &str| {
        let e = err(&mut s, tool, args);
        assert!(e.contains(part), "{e}");
    };
    said("scatter", json!({}), "\"colors\"");
    said("scatter", json!({"colors": "a", "coats": [{"color": "b"}]}), "not both");
    said("scatter", json!({"coats": [{"colour": "b"}]}), "did you mean \"color\"");
    said("scatter", json!({"colors": "a", "gap": 2}), "is for dashes");
    said("scatter", json!({"colors": "a", "size": [5, 2]}), "[least, most]");
    said("scatter", json!({"colors": "a", "count": 3, "density": 2}), "not both");
    said("scatter", json!({"colors": "a", "toward": "middle"}), "edges");
    said("scatter", json!({"colors": "a", "toward": "rim"}), "within");
    said("scatter", json!({"colors": "a", "falloff": 4}), "toward");
    said("scatter", json!({"colors": "a", "within": "below"}), "no layer below");
    said("scatter", json!({"colors": "a", "region": [40, 40, 5, 5]}), "nowhere");
    said("scatter", json!({"marks": "dashes", "colors": "a"}), "\"path\"");
    said("scatter", json!({"marks": "stamps"}), "nothing to copy");
    said("ragged_edge", json!({"color": "a"}), "\"side\"");
    said("ragged_edge", json!({"side": "left"}), "\"color\"");
    said("ragged_edge", json!({"path": [[0, 0], [9, 9]], "color": "a", "threads": 0.2}), "inward");
    said("ragged_edge", json!({"side": "left", "color": "a", "tears": [[2, 1, 1]]}), "share along the edge");
}
