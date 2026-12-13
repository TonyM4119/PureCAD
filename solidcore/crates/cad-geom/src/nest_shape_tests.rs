use super::*;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn part(rings: Vec<Vec<P>>) -> ShapePart {
    ShapePart {
        regions: vec![rings],
        turns: Turns::None,
        priority: 0,
    }
}

fn sheet(w: f64, l: f64, frame: f64, spacing: f64, part_in_part: bool) -> ShapeSheet {
    ShapeSheet {
        rings: vec![rect(0.0, 0.0, w, l)],
        frame,
        spacing,
        max_sheets: 1,
        part_in_part,
    }
}

/// Where a placed part's points went.
fn placed_bounds(p: &ShapePart, at: &Placement) -> (P, P) {
    let pts: Vec<P> = p
        .regions
        .iter()
        .flatten()
        .flatten()
        .map(|q| turned(*q, at.quarters))
        .map(|q| [q[0] + at.x, q[1] + at.y])
        .collect();
    let lo = pts
        .iter()
        .fold([f64::INFINITY; 2], |a, q| [a[0].min(q[0]), a[1].min(q[1])]);
    let hi = pts.iter().fold([f64::NEG_INFINITY; 2], |a, q| {
        [a[0].max(q[0]), a[1].max(q[1])]
    });
    (lo, hi)
}

#[test]
fn parts_stay_inside_the_frame_and_the_spacing_apart() {
    let parts = vec![
        part(vec![rect(0.0, 0.0, 30.0, 20.0)]),
        part(vec![rect(0.0, 0.0, 25.0, 25.0)]),
        part(vec![rect(0.0, 0.0, 10.0, 40.0)]),
    ];
    let nest = nest_shapes(&parts, &sheet(100.0, 80.0, 5.0, 3.0, true)).unwrap();
    assert_eq!(nest.placed.len(), 3, "all fit: {nest:?}");
    let boxes: Vec<(P, P)> = nest
        .placed
        .iter()
        .map(|at| placed_bounds(&parts[at.part], at))
        .collect();
    for (lo, hi) in &boxes {
        assert!(
            lo[0] >= 5.0 - 1e-9
                && lo[1] >= 5.0 - 1e-9
                && hi[0] <= 95.0 + 1e-9
                && hi[1] <= 75.0 + 1e-9,
            "inside the frame: {lo:?} {hi:?}"
        );
    }
    for (i, a) in boxes.iter().enumerate() {
        for b in boxes.iter().skip(i + 1) {
            let apart = a.1[0] + 3.0 <= b.0[0] + 1e-9
                || b.1[0] + 3.0 <= a.0[0] + 1e-9
                || a.1[1] + 3.0 <= b.0[1] + 1e-9
                || b.1[1] + 3.0 <= a.0[1] + 1e-9;
            assert!(apart, "{a:?} and {b:?} are the spacing apart");
        }
    }
}

#[test]
fn a_small_part_sits_in_a_hole_only_with_part_in_part() {
    // A 60 by 60 frame with a 40 by 40 hole, and a 20 by 20 part; the sheet holds the frame only.
    let ring = part(vec![
        rect(0.0, 0.0, 60.0, 60.0),
        rect(10.0, 10.0, 50.0, 50.0),
    ]);
    let small = ShapePart {
        priority: -1,
        ..part(vec![rect(0.0, 0.0, 20.0, 20.0)])
    };
    let parts = vec![ring, small];
    let with = nest_shapes(&parts, &sheet(64.0, 64.0, 0.0, 1.0, true)).unwrap();
    assert!(
        with.left.is_empty(),
        "the small part goes in the hole: {with:?}"
    );
    let without = nest_shapes(&parts, &sheet(64.0, 64.0, 0.0, 1.0, false)).unwrap();
    assert_eq!(
        without.left,
        vec![1],
        "without part-in-part there is no room: {without:?}"
    );
}

#[test]
fn an_l_shape_lets_a_part_into_its_corner() {
    // An L 60 wide and 60 tall with arms 20 thick leaves a 40 by 40 corner a box packs into, where
    // a box packing by rectangles could not.
    let l = part(vec![vec![
        [0.0, 0.0],
        [60.0, 0.0],
        [60.0, 20.0],
        [20.0, 20.0],
        [20.0, 60.0],
        [0.0, 60.0],
    ]]);
    let block = ShapePart {
        priority: -1,
        ..part(vec![rect(0.0, 0.0, 35.0, 35.0)])
    };
    let nest = nest_shapes(&[l, block], &sheet(62.0, 62.0, 0.0, 1.0, false)).unwrap();
    assert!(
        nest.left.is_empty(),
        "the block fits in the L's corner: {nest:?}"
    );
}

#[test]
fn a_part_too_big_is_left_and_bad_input_is_refused() {
    let nest = nest_shapes(
        &[part(vec![rect(0.0, 0.0, 200.0, 10.0)])],
        &sheet(100.0, 100.0, 0.0, 0.0, true),
    )
    .unwrap();
    assert_eq!(nest.left, vec![0]);
    assert!(
        nest_shapes(
            &[],
            &ShapeSheet {
                max_sheets: 0,
                ..sheet(10.0, 10.0, 0.0, 0.0, true)
            }
        )
        .is_err()
    );
    assert!(
        nest_shapes(
            &[part(vec![vec![[f64::NAN, 0.0], [1.0, 0.0], [1.0, 1.0]]])],
            &sheet(10.0, 10.0, 0.0, 0.0, true)
        )
        .is_err()
    );
    assert!(
        nest_shapes(
            &[],
            &ShapeSheet {
                rings: Vec::new(),
                ..sheet(10.0, 10.0, 0.0, 0.0, true)
            }
        )
        .is_err()
    );
}

#[test]
fn quarter_turns_are_tried_when_allowed() {
    // A 70 by 10 strip fits a 20 by 80 sheet only turned.
    let strip = ShapePart {
        turns: Turns::All,
        ..part(vec![rect(0.0, 0.0, 70.0, 10.0)])
    };
    let nest = nest_shapes(&[strip], &sheet(20.0, 80.0, 0.0, 0.0, true)).unwrap();
    assert_eq!(nest.placed.len(), 1);
    assert_eq!(nest.placed[0].quarters % 2, 1, "turned a quarter: {nest:?}");
}

#[test]
fn the_hull_wraps_the_points() {
    let h = hull(&[
        [0.0, 0.0],
        [2.0, 0.0],
        [1.0, 0.5],
        [2.0, 2.0],
        [0.0, 2.0],
        [1.0, 1.0],
    ]);
    assert_eq!(h.len(), 4, "{h:?}");
    assert!(
        (area2(&h) - 8.0).abs() < 1e-12,
        "counter-clockwise, 2 by 2: {h:?}"
    );
    assert_eq!(hull(&[[1.0, 1.0], [1.0, 1.0]]), vec![[1.0, 1.0]]);
}

#[test]
fn true_shape_3d_stacks_and_nests_by_outline() {
    // Two 40 by 40 plates 10 high in a 45 by 45 by 30 volume: one on the other.
    let plate = part(vec![rect(0.0, 0.0, 40.0, 40.0)]);
    let nest = nest_shapes_3d(
        &[plate.clone(), plate],
        &[10.0, 10.0],
        &sheet(45.0, 45.0, 0.0, 1.0, true),
        30.0,
    )
    .unwrap();
    assert!(nest.left.is_empty(), "{nest:?}");
    let mut zs: Vec<f64> = nest.placed.iter().map(|p| p.z).collect();
    zs.sort_by(f64::total_cmp);
    assert!(
        zs[0].abs() < 1e-9 && (zs[1] - 11.0).abs() < 1e-9,
        "stacked a spacing up: {zs:?}"
    );
    // A frame and a block sit side by side on the floor: the block in the hole.
    let ring = part(vec![
        rect(0.0, 0.0, 60.0, 60.0),
        rect(10.0, 10.0, 50.0, 50.0),
    ]);
    let small = ShapePart {
        priority: -1,
        ..part(vec![rect(0.0, 0.0, 20.0, 20.0)])
    };
    let nest = nest_shapes_3d(
        &[ring, small],
        &[5.0, 5.0],
        &sheet(64.0, 64.0, 0.0, 1.0, true),
        5.0,
    )
    .unwrap();
    assert!(
        nest.left.is_empty(),
        "the block goes in the hole on the floor: {nest:?}"
    );
    assert!(
        nest_shapes_3d(
            &[part(vec![rect(0.0, 0.0, 1.0, 1.0)])],
            &[],
            &sheet(10.0, 10.0, 0.0, 0.0, true),
            10.0
        )
        .is_err()
    );
}
