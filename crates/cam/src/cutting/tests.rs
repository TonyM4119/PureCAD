// SPDX-License-Identifier: MIT
//! The 2D Profile cut, its order and its posts, against values worked out
//! by hand.

use super::*;
use crate::geom::{Contour, Region};
use crate::toolpath::Move;

fn tool() -> CuttingTool {
    CuttingTool { kerf: 1.5, pierce_height: 3.8, pierce_time: 0.5, cut_height: 1.5, feed: 2000.0, ..CuttingTool::new(1, CuttingKind::Plasma) }
}

fn op(parts: Vec<Region>) -> CuttingOp {
    CuttingOp {
        parts,
        tool: tool(),
        compensation: Compensation::Computer,
        lead_in: CutLead::line(3.0),
        lead_out: CutLead::line(1.0),
        pierce_clearance: 0.0,
        small_holes: None,
        clearance: 10.0,
        start: [0.0, 0.0],
    }
}

/// A 100 x 50 plate with a 20 mm hole at (25, 25).
fn plate() -> Region {
    Region::new(Contour::rectangle([0.0, 0.0], [100.0, 50.0]), vec![Contour::circle([25.0, 25.0], 10.0)])
}

fn d(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[test]
fn the_beam_runs_half_the_kerf_outside_parts_and_inside_holes() {
    let cuts = plan(&op(vec![plate()])).unwrap();
    assert_eq!(cuts.iter().map(|c| c.hole).collect::<Vec<_>>(), vec![true, false]);
    // The hole: counter-clockwise, every point 10 - 0.75 from its middle.
    assert!(cuts[0].path.is_ccw());
    for v in &cuts[0].path.vertices {
        assert!((d(v.pos(), [25.0, 25.0]) - 9.25).abs() < 1e-9);
    }
    // The outline: clockwise, the box grown by 0.75 with its corners rounded.
    assert!(!cuts[1].path.is_ccw());
    let area = 101.5 * 51.5 - (4.0 - std::f64::consts::PI) * 0.75 * 0.75;
    assert!((cuts[1].path.area().abs() - area).abs() < 1e-6);
}

#[test]
fn compensation_in_the_control_writes_the_outline_itself_in_the_same_order() {
    let o = CuttingOp { compensation: Compensation::Control, ..op(vec![plate()]) };
    let beam = plan(&o).unwrap();
    let written = programmed(&o).unwrap();
    assert_eq!(beam.len(), written.len());
    // The beam still runs 0.75 inside the hole, the program on its edge.
    for v in &beam[0].path.vertices {
        assert!((d(v.pos(), [25.0, 25.0]) - 9.25).abs() < 1e-9);
    }
    for v in &written[0].path.vertices {
        assert!((d(v.pos(), [25.0, 25.0]) - 10.0).abs() < 1e-9);
    }
    assert!((written[1].path.area().abs() - 5000.0).abs() < 1e-9);
    // Off: the beam on the outline too.
    let off = plan(&CuttingOp { compensation: Compensation::Off, ..op(vec![plate()]) }).unwrap();
    assert!((off[1].path.area().abs() - 5000.0).abs() < 1e-9);
}

#[test]
fn a_part_in_another_parts_hole_is_cut_before_that_hole_and_the_nearest_goes_next() {
    // A 200 square plate with a 100 square window; in the window a 20
    // square part with a 6 mm hole; and two loose squares far apart.
    let frame = Region::new(Contour::rectangle([0.0, 0.0], [200.0, 200.0]), vec![Contour::rectangle([50.0, 50.0], [150.0, 150.0]).reversed()]);
    let inner = Region::new(Contour::rectangle([90.0, 90.0], [110.0, 110.0]), vec![Contour::circle([100.0, 100.0], 3.0)]);
    let near = Region::new(Contour::rectangle([300.0, 0.0], [310.0, 10.0]), Vec::new());
    let far = Region::new(Contour::rectangle([-120.0, 0.0], [-110.0, 10.0]), Vec::new());
    let o = CuttingOp { start: [400.0, 0.0], ..op(vec![frame, inner, near, far]) };
    let cuts = plan(&o).unwrap();
    let seq: Vec<(usize, bool)> = cuts.iter().map(|c| (c.part, c.hole)).collect();
    // The square at x 300 is nearest the start; then the inner part's hole
    // and outline, the window, the plate, and the far square last.
    assert_eq!(seq, vec![(2, false), (1, true), (1, false), (0, true), (0, false), (3, false)]);
    let keys: Vec<(&Contour, [f64; 2], [f64; 2])> = cuts.iter().map(|c| (&c.path, c.pierce, c.exit)).collect();
    // The order of what is already in order is kept.
    assert_eq!(cut_order(&keys, [400.0, 0.0]), vec![0, 1, 2, 3, 4, 5]);
}

#[test]
fn leads_lie_on_the_waste_side_and_keep_the_pierce_clearance() {
    // A line lead square to the plate's long side: the pierce 3 mm out.
    let cuts = plan(&op(vec![plate()])).unwrap();
    let outline = &cuts[1];
    let s = outline.path.vertices[0].pos();
    assert!((s[0] - 50.0).abs() < 1e-9, "{s:?}");
    assert!((d(outline.pierce, s) - 3.0).abs() < 1e-9);
    assert!(outline.pierce[1] < -0.75 || outline.pierce[1] > 50.75);
    // The lead out: 1 mm square to the outline, outside.
    assert!((d(outline.exit, s) - 1.0).abs() < 1e-9);
    assert!(!Contour::rectangle([0.0, 0.0], [100.0, 50.0]).contains(outline.exit));
    // The pierce clearance makes a shorter lead longer.
    let far = plan(&CuttingOp { pierce_clearance: 5.0, ..op(vec![plate()]) }).unwrap();
    assert!((d(far[1].pierce, far[1].path.vertices[0].pos()) - 5.0).abs() < 1e-9);
    // At 45 degrees, 5 mm off the outline means a 5 * sqrt 2 lead.
    let leaning = CutLead { perpendicular: false, ..CutLead::line(1.0) };
    let far = plan(&CuttingOp { pierce_clearance: 5.0, lead_in: leaning, ..op(vec![plate()]) }).unwrap();
    let p = far[1].pierce;
    assert!((d(p, far[1].path.vertices[0].pos()) - 5.0 * 2f64.sqrt()).abs() < 1e-9);
    assert!((p[1] - -5.75).abs() < 1e-9 || (p[1] - 55.75).abs() < 1e-9, "{p:?}");
}

#[test]
fn an_arc_lead_meets_the_outline_along_it() {
    let o = CuttingOp { lead_in: CutLead::arc(2.0, 1.0), lead_out: CutLead::arc(2.0, 0.5), ..op(vec![plate()]) };
    let cuts = plan(&o).unwrap();
    let c = &cuts[1];
    let s = c.path.vertices[0].pos();
    // In: a line from the pierce, then a quarter circle of 2 ending at the start.
    assert_eq!(c.lead_in.len(), 2);
    let arc = c.lead_in[1];
    let (center, ccw) = arc.arc.unwrap();
    assert!(ccw);
    assert!((d(center, s) - 2.0).abs() < 1e-9 && (d(arc.start, center) - 2.0).abs() < 1e-9);
    assert_eq!(arc.end, s);
    // The pierce: 2 back along the cut and 2 + 1 out from it.
    assert!((d(c.pierce, s) - (2.0f64 * 2.0 + 3.0 * 3.0).sqrt()).abs() < 1e-9);
    // Out: a quarter circle of 2 and 0.5 on, 2 on along the cut and 2.5 out.
    assert!((d(c.exit, s) - (2.0f64 * 2.0 + 2.5 * 2.5).sqrt()).abs() < 1e-9);
    // The whole lead outside the plate (the waste).
    let part = Contour::rectangle([0.0, 0.0], [100.0, 50.0]);
    assert!(!part.contains(c.pierce) && !part.contains(arc.start) && !part.contains(c.exit));
}

#[test]
fn small_holes_are_cut_slower_and_pierced_in_their_middle() {
    let part =
        Region::new(Contour::rectangle([0.0, 0.0], [40.0, 40.0]), vec![Contour::circle([20.0, 20.0], 2.0), Contour::circle([10.0, 10.0], 5.0)]);
    let o = CuttingOp { small_holes: Some(SmallHoles { diameter: 5.0, feed_percent: 50.0 }), ..op(vec![part]) };
    let cuts = plan(&o).unwrap();
    let small: Vec<&PlannedCut> = cuts.iter().filter(|c| c.small).collect();
    assert_eq!(small.len(), 1);
    assert_eq!(small[0].feed, 1000.0);
    // Its 3 mm lead would cross it (the beam's circle is 1.25 round): pierced at the middle.
    assert_eq!(small[0].pierce, [20.0, 20.0]);
    // The 10 mm hole keeps its lead and the full feed.
    let big = cuts.iter().find(|c| c.hole && !c.small).unwrap();
    assert_eq!(big.feed, 2000.0);
    assert!((d(big.pierce, [10.0, 10.0]) - (4.25 - 3.0)).abs() < 1e-9);
}

#[test]
fn the_torch_pierces_high_waits_and_cuts_low() {
    let p = cutting_toolpath(&op(vec![plate()])).unwrap();
    assert_eq!(p.dwells.len(), 2);
    for dw in &p.dwells {
        assert_eq!(p.moves[dw.after].to()[2], 3.8);
        assert_eq!(dw.seconds, 0.5);
    }
    assert!(p.moves.iter().filter(|m| !matches!(m, Move::Rapid { .. })).all(|m| m.to()[2] == 1.5));
    // The leads are links: one in and one out per cut.
    assert_eq!(p.links.len(), 4);
    // The cut length: the two drops from the pierce height, the two
    // paths and the leads (3 + 1 each).
    let hole = 2.0 * std::f64::consts::PI * 9.25;
    let outline = 2.0 * (100.0 + 50.0) + 2.0 * std::f64::consts::PI * 0.75;
    let length = p.cut_length() - 2.0 * (3.8 - 1.5);
    assert!((length - (hole + outline + 8.0)).abs() < 1e-6, "{length}");
}

#[test]
fn bad_input_is_refused_in_words() {
    for bad in [
        CuttingOp { tool: CuttingTool { kerf: -1.0, ..tool() }, ..op(vec![plate()]) },
        CuttingOp { tool: CuttingTool { pierce_height: 1.0, ..tool() }, ..op(vec![plate()]) },
        CuttingOp { tool: CuttingTool { feed: f64::NAN, ..tool() }, ..op(vec![plate()]) },
        CuttingOp { lead_in: CutLead::arc(0.0, 1.0), ..op(vec![plate()]) },
        CuttingOp { clearance: 1.0, ..op(vec![plate()]) },
        CuttingOp { small_holes: Some(SmallHoles { diameter: 5.0, feed_percent: 0.0 }), ..op(vec![plate()]) },
        op(Vec::new()),
    ] {
        let e = plan(&bad).unwrap_err();
        assert!(e.message.ends_with('.'), "{}", e.message);
    }
    // A hole narrower than the kerf.
    let tiny = Region::new(Contour::rectangle([0.0, 0.0], [40.0, 40.0]), vec![Contour::circle([20.0, 20.0], 0.5)]);
    assert!(plan(&op(vec![tiny])).is_err());
}

fn program(o: &CuttingOp) -> CuttingProgram {
    CuttingProgram {
        name: "Sheet1".into(),
        comment: String::new(),
        work_offset: 1,
        operations: vec![CuttingProgramOp {
            name: "2D Profile1".into(),
            tool: o.tool.clone(),
            compensation: o.compensation,
            clearance: o.clearance,
            cuts: programmed(o).unwrap(),
        }],
    }
}

#[test]
fn the_plasma_post_switches_the_torch_and_its_height_control_round_each_cut() {
    let part =
        Region::new(Contour::rectangle([0.0, 0.0], [40.0, 40.0]), vec![Contour::circle([20.0, 20.0], 2.0), Contour::circle([10.0, 10.0], 5.0)]);
    let o = CuttingOp { small_holes: Some(SmallHoles { diameter: 5.0, feed_percent: 50.0 }), ..op(vec![part]) };
    let plasma = cutting_dialect("plasma_generic").unwrap();
    let g = post_cutting(&program(&o), &plasma, &CuttingPostSettings::default()).unwrap();
    let count = |w: &str| g.lines().filter(|l| *l == w).count();
    assert_eq!(count("M3"), 3, "{g}");
    assert_eq!(count("M5"), 3);
    assert_eq!(count("G4 P0.5"), 3);
    // Height control on the outline and the big hole, not the small hole.
    assert_eq!(count("M64 P0"), 2);
    assert_eq!(count("M65 P0"), 2);
    assert!(g.lines().any(|l| l == "G0 Z3.8"));
    assert!(g.lines().any(|l| l.starts_with("G1 Z1.5 F2000")));
    assert!(g.lines().any(|l| l.contains("F1000")));
    assert!(g.lines().any(|l| l.starts_with("G2 ") || l.starts_with("G3 ")));
    assert!(!g.contains("G41"));
    assert_eq!(g.lines().last(), Some("M30"));
    // Each torch on comes after the head is at the pierce height, and the
    // dwell right after it.
    let lines: Vec<&str> = g.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if *l == "M3" {
            assert!(lines[i - 1].starts_with("G0 Z3.8"), "{}", lines[i - 1]);
            assert_eq!(lines[i + 1], "G4 P0.5");
        }
    }
    // M07 and M08 by the setting; the control's compensation G41 and G40.
    let o = CuttingOp { compensation: Compensation::Control, ..o };
    let settings = CuttingPostSettings { torch: TorchCodes::M7M8, ..Default::default() };
    let g = post_cutting(&program(&o), &plasma, &settings).unwrap();
    assert_eq!(g.lines().filter(|l| *l == "M07").count(), 3);
    assert_eq!(g.lines().filter(|l| *l == "M08").count(), 3);
    assert_eq!(g.lines().filter(|l| *l == "G41 D1").count(), 3);
    assert_eq!(g.lines().filter(|l| *l == "G40").count(), 3);
    assert!(g.contains("set D1 to 0.75"));
    // The program's outline is the drawn one: X40 is on it, X40.75 is not.
    assert!(g.contains("X40 ") || g.contains("X40\n"));
    assert!(!g.contains("X40.75"));
}

#[test]
fn the_laser_and_waterjet_posts_write_their_own_process_only() {
    let laser = CuttingOp { tool: CuttingTool { power: Some(50.0), ..CuttingTool::new(2, CuttingKind::Laser) }, ..op(vec![plate()]) };
    let d = cutting_dialect("laser_generic").unwrap();
    let g = post_cutting(&program(&laser), &d, &CuttingPostSettings::default()).unwrap();
    assert_eq!(g.lines().filter(|l| *l == "M3 S500").count(), 2, "{g}");
    // No height control on a laser.
    assert!(!g.contains("M64"));
    // A laser tool on the plasma post is refused.
    let plasma = cutting_dialect("plasma_generic").unwrap();
    assert!(post_cutting(&program(&laser), &plasma, &CuttingPostSettings::default()).is_err());
    // A waterjet without Z moves: no Z word anywhere.
    let jet = CuttingOp { tool: CuttingTool::new(3, CuttingKind::Waterjet), clearance: 5.0, ..op(vec![plate()]) };
    let d = cutting_dialect("waterjet_generic").unwrap();
    let g = post_cutting(&program(&jet), &d, &CuttingPostSettings { z_moves: false, ..Default::default() }).unwrap();
    assert!(!g.contains(" Z") && !g.contains("NaN"), "{g}");
    assert_eq!(g.lines().filter(|l| *l == "G4 P2").count(), 2);
    // A machine code with anything but letters, digits and spaces is refused.
    let bad = CuttingPostSettings { thc_on: "M64\nM30".into(), ..Default::default() };
    assert!(post_cutting(&program(&jet), &d, &bad).is_err());
}
