use super::*;

fn part(width: f64, length: f64) -> Part {
    Part {
        width,
        length,
        turns: Turns::All,
        priority: 0,
    }
}

fn sheet(width: f64, length: f64) -> Sheet {
    Sheet {
        width,
        length,
        frame: 0.0,
        spacing: 0.0,
        max_sheets: 1,
    }
}

/// Each placed footprint, as (sheet, x0, y0, x1, y1).
fn footprints(parts: &[Part], nest: &Nest) -> Vec<(usize, f64, f64, f64, f64)> {
    nest.placed
        .iter()
        .map(|p| {
            let q = &parts[p.part];
            let (w, h) = if p.quarters % 2 == 0 {
                (q.width, q.length)
            } else {
                (q.length, q.width)
            };
            (p.sheet, p.x, p.y, p.x + w, p.y + h)
        })
        .collect()
}

/// No two footprints on one sheet come closer than `gap`, and each stays `frame` inside its sheet.
fn check(parts: &[Part], s: &Sheet, nest: &Nest) {
    let f = footprints(parts, nest);
    for (i, a) in f.iter().enumerate() {
        assert!(
            a.1 >= s.frame - 1e-9 && a.2 >= s.frame - 1e-9,
            "{a:?} inside the frame"
        );
        assert!(
            a.3 <= s.width - s.frame + 1e-9 && a.4 <= s.length - s.frame + 1e-9,
            "{a:?} inside the frame"
        );
        for b in &f[i + 1..] {
            if a.0 != b.0 {
                continue;
            }
            let apart = a.3 + s.spacing <= b.1 + 1e-9
                || b.3 + s.spacing <= a.1 + 1e-9
                || a.4 + s.spacing <= b.2 + 1e-9
                || b.4 + s.spacing <= a.2 + 1e-9;
            assert!(apart, "{a:?} and {b:?} closer than {}", s.spacing);
        }
    }
}

#[test]
fn four_squares_fill_a_sheet_exactly() {
    let parts = [part(50.0, 50.0); 4];
    let s = sheet(100.0, 100.0);
    let nest = nest_rectangles(&parts, &s).unwrap();
    assert_eq!(nest.placed.len(), 4);
    assert!(nest.left.is_empty());
    assert_eq!(nest.sheets, 1);
    check(&parts, &s, &nest);
}

#[test]
fn a_long_part_turns_to_fit_and_not_when_turning_is_off() {
    let s = sheet(40.0, 100.0);
    let long = [part(90.0, 30.0)];
    let nest = nest_rectangles(&long, &s).unwrap();
    assert_eq!(
        nest.placed[0].quarters % 2,
        1,
        "turned a quarter to fit the sheet's length"
    );
    let fixed = [Part {
        turns: Turns::None,
        ..long[0]
    }];
    let nest = nest_rectangles(&fixed, &s).unwrap();
    assert_eq!(nest.left, [0], "left out: it only fits turned");
    let half = [Part {
        turns: Turns::HalfOnly,
        ..long[0]
    }];
    assert_eq!(nest_rectangles(&half, &s).unwrap().left, [0]);
    let quarter = [Part {
        turns: Turns::QuarterOnly,
        ..long[0]
    }];
    assert_eq!(
        nest_rectangles(&quarter, &s).unwrap().placed[0].quarters % 2,
        1
    );
}

#[test]
fn spacing_and_frame_are_kept() {
    let parts = [part(20.0, 20.0); 9];
    let s = Sheet {
        width: 100.0,
        length: 100.0,
        frame: 5.0,
        spacing: 10.0,
        max_sheets: 1,
    };
    let nest = nest_rectangles(&parts, &s).unwrap();
    // (100 - 2*5 + 10) / (20 + 10) = 3.33: three a row, nine in all.
    assert_eq!(nest.placed.len(), 9);
    check(&parts, &s, &nest);
}

#[test]
fn more_parts_go_on_more_sheets_up_to_the_limit() {
    let parts = [part(60.0, 60.0); 5];
    let s = Sheet {
        max_sheets: 3,
        ..sheet(100.0, 100.0)
    };
    let nest = nest_rectangles(&parts, &s).unwrap();
    assert_eq!(nest.sheets, 3);
    assert_eq!(nest.placed.len(), 3);
    assert_eq!(
        nest.left,
        [3, 4],
        "the last ones in input order are left out"
    );
    check(&parts, &s, &nest);
}

#[test]
fn higher_priority_goes_first() {
    let mut parts = [part(80.0, 80.0), part(80.0, 80.0)];
    parts[1].priority = 5;
    let nest = nest_rectangles(&parts, &sheet(100.0, 100.0)).unwrap();
    assert_eq!(nest.placed.len(), 1);
    assert_eq!(nest.placed[0].part, 1);
    assert_eq!(nest.left, [0]);
}

#[test]
fn a_part_bigger_than_the_sheet_is_left_out_and_the_rest_placed() {
    let parts = [part(200.0, 10.0), part(10.0, 10.0)];
    let nest = nest_rectangles(&parts, &sheet(100.0, 100.0)).unwrap();
    assert_eq!(nest.left, [0]);
    assert_eq!(nest.placed.len(), 1);
}

#[test]
fn the_same_input_gives_the_same_layout() {
    let parts: Vec<Part> = (0..40)
        .map(|i: i32| part(5.0 + f64::from(i * 7 % 23), 4.0 + f64::from(i * 5 % 19)))
        .collect();
    let s = Sheet {
        width: 120.0,
        length: 80.0,
        frame: 2.0,
        spacing: 1.5,
        max_sheets: 10,
    };
    let a = nest_rectangles(&parts, &s).unwrap();
    assert_eq!(a, nest_rectangles(&parts, &s).unwrap());
    assert_eq!(a.placed.len() + a.left.len(), parts.len());
    check(&parts, &s, &a);
}

#[test]
fn hostile_sizes_are_refused_not_panicked_on() {
    let s = sheet(100.0, 100.0);
    for bad in [f64::NAN, f64::INFINITY, -1.0, 0.0] {
        assert!(nest_rectangles(&[part(bad, 1.0)], &s).is_err());
        assert!(nest_rectangles(&[part(1.0, 1.0)], &sheet(bad, 1.0)).is_err());
        assert!(
            nest_rectangles(&[part(1.0, 1.0)], &Sheet { spacing: bad, ..s }).is_err() || bad >= 0.0
        );
    }
    assert!(nest_rectangles(&[part(1.0, 1.0)], &Sheet { max_sheets: 0, ..s }).is_err());
    // A frame wider than half the sheet leaves no room: everything is left out.
    let nest = nest_rectangles(&[part(1.0, 1.0)], &Sheet { frame: 60.0, ..s }).unwrap();
    assert_eq!(nest.left, [0]);
}
