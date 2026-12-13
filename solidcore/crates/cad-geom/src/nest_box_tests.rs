use super::*;

fn part(w: f64, l: f64, h: f64) -> BoxPart {
    BoxPart {
        width: w,
        length: l,
        height: h,
        turns: Turns::None,
        priority: 0,
        tip: false,
    }
}

fn volume(w: f64, l: f64, h: f64, frame: f64, spacing: f64) -> Volume {
    Volume {
        width: w,
        length: l,
        height: h,
        frame,
        spacing,
        max_volumes: 1,
    }
}

fn cell(p: &BoxPart, at: &BoxPlacement) -> Cell {
    let [w, l, h] = match at.tip {
        1 => [p.width, p.height, p.length],
        2 => [p.height, p.length, p.width],
        _ => [p.width, p.length, p.height],
    };
    let (w, l) = if at.at.quarters % 2 == 1 {
        (l, w)
    } else {
        (w, l)
    };
    Cell {
        lo: [at.at.x, at.at.y, at.z],
        hi: [at.at.x + w, at.at.y + l, at.z + h],
    }
}

#[test]
fn parts_fill_the_floor_then_stack_and_stay_apart_inside_the_frame() {
    // Four 40 by 40 by 20 parts in a 90 by 50 by 100 volume: two fit on the floor, two on top.
    let parts = vec![part(40.0, 40.0, 20.0); 4];
    let nest = nest_boxes(&parts, &volume(90.0, 50.0, 100.0, 2.0, 3.0)).unwrap();
    assert!(nest.left.is_empty(), "{nest:?}");
    let cells: Vec<Cell> = nest
        .placed
        .iter()
        .map(|at| cell(&parts[at.at.part], at))
        .collect();
    assert_eq!(
        cells
            .iter()
            .filter(|c| (c.lo[2] - 2.0).abs() < 1e-9)
            .count(),
        2,
        "two on the floor: {cells:?}"
    );
    for c in &cells {
        assert!(
            c.lo.iter().all(|v| *v >= 2.0 - 1e-9),
            "inside the frame: {c:?}"
        );
        assert!(
            c.hi[0] <= 88.0 + 1e-9 && c.hi[1] <= 48.0 + 1e-9 && c.hi[2] <= 98.0 + 1e-9,
            "inside the frame: {c:?}"
        );
    }
    for (i, a) in cells.iter().enumerate() {
        for b in cells.iter().skip(i + 1) {
            assert!(
                !a.clashes(b, 3.0 - 1e-6),
                "{a:?} and {b:?} are the spacing apart"
            );
        }
    }
}

#[test]
fn a_part_too_tall_is_left_and_bad_input_is_refused() {
    let nest = nest_boxes(
        &[part(10.0, 10.0, 200.0)],
        &volume(100.0, 100.0, 100.0, 0.0, 0.0),
    )
    .unwrap();
    assert_eq!(nest.left, vec![0]);
    assert!(
        nest_boxes(
            &[part(10.0, 10.0, 10.0)],
            &volume(0.0, 10.0, 10.0, 0.0, 0.0)
        )
        .is_err()
    );
    assert!(
        nest_boxes(
            &[part(f64::NAN, 10.0, 10.0)],
            &volume(10.0, 10.0, 10.0, 0.0, 0.0)
        )
        .is_err()
    );
    assert!(
        nest_boxes(
            &[],
            &Volume {
                max_volumes: 0,
                ..volume(10.0, 10.0, 10.0, 0.0, 0.0)
            }
        )
        .is_err()
    );
}

#[test]
fn a_quarter_turn_lets_a_long_part_in() {
    let long = BoxPart {
        turns: Turns::All,
        ..part(70.0, 10.0, 10.0)
    };
    let nest = nest_boxes(&[long], &volume(20.0, 80.0, 20.0, 0.0, 0.0)).unwrap();
    assert_eq!(nest.placed.len(), 1);
    assert_eq!(nest.placed[0].at.quarters % 2, 1);
}

#[test]
fn a_tall_part_lies_down_when_it_may_tip() {
    // 10 by 10 by 80 in a 100 by 100 by 20 volume: it fits only on its side.
    let tall = part(10.0, 10.0, 80.0);
    let room = volume(100.0, 100.0, 20.0, 0.0, 0.0);
    assert_eq!(
        nest_boxes(&[tall], &room).unwrap().left,
        vec![0],
        "upright it does not fit"
    );
    let tipping = BoxPart { tip: true, ..tall };
    let nest = nest_boxes(&[tipping], &room).unwrap();
    assert_eq!(nest.placed.len(), 1);
    let c = cell(&tipping, &nest.placed[0]);
    assert!(c.hi[2] - c.lo[2] <= 20.0 + 1e-9, "lying down: {c:?}");
}
