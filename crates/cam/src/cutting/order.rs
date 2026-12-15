// SPDX-License-Identifier: MIT
//! The order sheet parts are cut in.
//!
//! An outline cut free may shift on the slats, so nothing inside it may be
//! cut after it: every hole before the outline round it, and a part lying
//! in another part's hole (part in part) before that hole. That leaves
//! the inner-most outlines first. Among the outlines whose insides are all
//! cut, the one whose pierce is nearest where the head is goes next, which
//! keeps the travel between cuts short.

use cavalier_contours::polyline::PlineSource;

use crate::geom::Contour;
use crate::ops::path::dist2;

/// The order to cut `loops` in (each a closed outline, with where it is
/// pierced and where the head leaves it), starting with the head at
/// `start`: indices into `loops`.
pub fn cut_order(loops: &[(&Contour, [f64; 2], [f64; 2])], start: [f64; 2]) -> Vec<usize> {
    let n = loops.len();
    // inside[i]: the outlines lying inside outline i.
    let areas: Vec<f64> = loops.iter().map(|(c, _, _)| c.area().abs()).collect();
    // Each outline's box: one can only lie inside another whose box holds its box.
    let boxes: Vec<Option<[f64; 4]>> = loops.iter().map(|(c, _, _)| c.to_pline().extents().map(|e| [e.min_x, e.min_y, e.max_x, e.max_y])).collect();
    let holds = |i: usize, j: usize| match (boxes[i], boxes[j]) {
        (Some(a), Some(b)) => a[0] <= b[0] + 1e-9 && a[1] <= b[1] + 1e-9 && a[2] >= b[2] - 1e-9 && a[3] >= b[3] - 1e-9,
        _ => false,
    };
    let mut waiting = vec![0usize; n];
    let mut outer_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (j, (cj, _, _)) in loops.iter().enumerate() {
        let Some(p) = cj.vertices.first().map(|v| v.pos()) else { continue };
        for (i, (ci, _, _)) in loops.iter().enumerate() {
            if i != j && areas[j] < areas[i] && holds(i, j) && ci.contains(p) {
                // j must be cut before i.
                waiting[i] += 1;
                outer_of[j].push(i);
            }
        }
    }
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    let mut at = start;
    while out.len() < n {
        let next = (0..n).filter(|&i| !done[i] && waiting[i] == 0).min_by(|&a, &b| dist2(loops[a].1, at).total_cmp(&dist2(loops[b].1, at)));
        // Outlines that contain each other both ways (two the same) wait
        // on each other: the nearest of what is left breaks the tie.
        let next = next.or_else(|| (0..n).filter(|&i| !done[i]).min_by(|&a, &b| dist2(loops[a].1, at).total_cmp(&dist2(loops[b].1, at))));
        let Some(i) = next else { break };
        done[i] = true;
        out.push(i);
        at = loops[i].2;
        for &o in &outer_of[i] {
            waiting[o] = waiting[o].saturating_sub(1);
        }
    }
    out
}
