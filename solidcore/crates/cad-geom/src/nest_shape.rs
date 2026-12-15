//! Laying parts out flat on sheets by their true outlines (the 2D true-shape arrangement), where
//! [`crate::nest`] packs their bounding rectangles.
//!
//! A part is a list of regions, each one or more closed rings filled even-odd (an outline and the
//! holes in it); the part covers the union of its regions. A sheet is likewise rings filled
//! even-odd (its outline, and anything cut out of it). Parts turn by quarter turns only.
//!
//! The method works on a grid of square cells laid over the sheet. Every outline is drawn onto it
//! conservatively: a cell a part or a sheet edge touches counts as covered. A placed part blocks its
//! cells grown by the spacing, and the sheet's edge blocks the cells within the frame, so two
//! parts are never nearer than the spacing nor a part nearer the edge than the frame (they may be
//! up to a cell or two further apart than that). Each part goes to the lowest, then leftmost,
//! place it fits, in any allowed turn, on the first sheet that has room, taking a new sheet when
//! none has. Parts go in by priority (highest first), then largest area first, then input order,
//! so the same input always gives the same layout.
//!
//! With part-in-part a part may sit in a hole of another part; without it a placed part blocks its
//! holes too.

use crate::nest::{Invalid, Nest, Placement, Turns};

/// A point `[x, y]`.
type P = [f64; 2];

/// The most cells a sheet's grid has along either side.
const MAX_CELLS: f64 = 1200.0;
/// The fewest cells along a sheet's longer side.
const MIN_CELLS: f64 = 300.0;

/// One part to place: its regions as it lies unturned (see the module docs).
#[derive(Clone, Debug, PartialEq)]
pub struct ShapePart {
    /// Each region's rings, filled even-odd; the part is their union.
    pub regions: Vec<Vec<Vec<P>>>,
    /// The turns it may take.
    pub turns: Turns,
    /// Higher goes first.
    pub priority: i32,
}

/// The sheets parts go on: all the same outline.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeSheet {
    /// The sheet's rings, filled even-odd.
    pub rings: Vec<Vec<P>>,
    /// Kept clear inside the sheet's edge.
    pub frame: f64,
    /// Kept clear between parts.
    pub spacing: f64,
    /// The most sheets to use (1 or more).
    pub max_sheets: usize,
    /// A part may sit in another part's hole.
    pub part_in_part: bool,
}

/// A grid of cells, a bit each (set: covered or blocked), row by row from the bottom.
#[derive(Clone, Debug)]
struct Grid {
    w: usize,
    h: usize,
    words: usize,
    bits: Vec<u64>,
}

impl Grid {
    fn new(w: usize, h: usize) -> Self {
        let words = w.div_ceil(64).max(1);
        Self {
            w,
            h,
            words,
            bits: vec![0; words * h],
        }
    }

    fn row(&self, j: usize) -> &[u64] {
        self.bits
            .get(j * self.words..(j + 1) * self.words)
            .unwrap_or(&[])
    }

    fn set(&mut self, i: usize, j: usize) {
        if i < self.w
            && j < self.h
            && let Some(word) = self.bits.get_mut(j * self.words + i / 64)
        {
            *word |= 1 << (i % 64);
        }
    }

    fn get(&self, i: usize, j: usize) -> bool {
        i < self.w
            && j < self.h
            && self
                .bits
                .get(j * self.words + i / 64)
                .is_some_and(|w| w >> (i % 64) & 1 == 1)
    }

    /// Whether `part` placed with its cell (0, 0) on cell (`px`, `py`) meets no set cell.
    fn fits(&self, part: &Grid, px: usize, py: usize) -> bool {
        if px + part.w > self.w || py + part.h > self.h {
            return false;
        }
        for r in 0..part.h {
            let row = self.row(py + r);
            for (k, &want) in part.row(r).iter().enumerate() {
                if want == 0 {
                    continue;
                }
                let at = px + 64 * k;
                let (wi, shift) = (at / 64, at % 64);
                let low = row.get(wi).copied().unwrap_or(u64::MAX) >> shift;
                let high = if shift == 0 {
                    0
                } else {
                    row.get(wi + 1).copied().unwrap_or(u64::MAX) << (64 - shift)
                };
                if (low | high) & want != 0 {
                    return false;
                }
            }
        }
        true
    }

    /// Set every cell `part`'s set cells cover, with its cell (0, 0) on cell (`px`, `py`) (which
    /// may lie off the grid: what falls off is dropped).
    fn stamp(&mut self, part: &Grid, px: isize, py: isize) {
        for j in 0..part.h {
            for i in 0..part.w {
                if part.get(i, j) {
                    let (x, y) = (px + i as isize, py + j as isize);
                    if x >= 0 && y >= 0 {
                        self.set(x as usize, y as usize);
                    }
                }
            }
        }
    }

    /// Grown by `d` cells each way (a square), into a grid `d` larger on every side.
    fn grown(&self, d: usize) -> Grid {
        let mut out = Grid::new(self.w + 2 * d, self.h + 2 * d);
        // Along x first, then along y.
        let mut wide = Grid::new(self.w + 2 * d, self.h);
        for j in 0..self.h {
            for i in 0..self.w {
                if self.get(i, j) {
                    for x in i..=i + 2 * d {
                        wide.set(x, j);
                    }
                }
            }
        }
        for j in 0..wide.h {
            for i in 0..wide.w {
                if wide.get(i, j) {
                    for y in j..=j + 2 * d {
                        out.set(i, y);
                    }
                }
            }
        }
        out
    }
}

/// The rings' points as `[x, y]` pairs that close (the last joins the first).
fn edges(ring: &[P]) -> impl Iterator<Item = (P, P)> + '_ {
    ring.iter()
        .zip(ring.iter().skip(1).chain(ring.first()))
        .map(|(a, b)| (*a, *b))
}

/// Twice a ring's signed area.
fn area2(ring: &[P]) -> f64 {
    edges(ring).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum()
}

/// Draw `rings` (even-odd) on `g`, whose cell (0, 0) has its least corner at `origin` and whose
/// cells are `c` wide: a cell whose centre is inside, and every cell an edge passes through.
fn draw(g: &mut Grid, rings: &[Vec<P>], origin: P, c: f64) {
    fill(g, rings, origin, c);
    draw_edges(g, rings, origin, c);
}

/// Set the cells of `g` whose centres `rings` hold (even-odd).
fn fill(g: &mut Grid, rings: &[Vec<P>], origin: P, c: f64) {
    let mut xs: Vec<f64> = Vec::new();
    for j in 0..g.h {
        let y = origin[1] + (j as f64 + 0.5) * c;
        xs.clear();
        for ring in rings {
            for (a, b) in edges(ring) {
                if (a[1] <= y) != (b[1] <= y) {
                    xs.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.chunks(2) {
            if let [x0, x1] = pair {
                let first = ((x0 - origin[0]) / c - 0.5).ceil().max(0.0);
                let last = ((x1 - origin[0]) / c - 0.5).floor();
                let mut i = first;
                while i <= last && i < g.w as f64 {
                    g.set(i as usize, j);
                    i += 1.0;
                }
            }
        }
    }
}

/// Set every cell of `g` an edge of `rings` runs through, sampled finer than a cell.
fn draw_edges(g: &mut Grid, rings: &[Vec<P>], origin: P, c: f64) {
    for ring in rings {
        for (a, b) in edges(ring) {
            let len = crate::det::hypot(b[0] - a[0], b[1] - a[1]);
            let steps = ((len / (c * 0.25)).ceil() as usize).max(1);
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                let x = (a[0] + (b[0] - a[0]) * t - origin[0]) / c;
                let y = (a[1] + (b[1] - a[1]) * t - origin[1]) / c;
                if x >= 0.0 && y >= 0.0 {
                    g.set(x as usize, y as usize);
                }
            }
        }
    }
}

/// A point turned by `quarters` quarter turns counter-clockwise about the origin.
fn turned(p: P, quarters: u8) -> P {
    match quarters % 4 {
        0 => p,
        1 => [-p[1], p[0]],
        2 => [-p[0], -p[1]],
        _ => [p[1], -p[0]],
    }
}

/// The least and greatest corners of the points of `rings`.
fn bounds<'a>(rings: impl Iterator<Item = &'a Vec<P>>) -> Option<(P, P)> {
    let mut out: Option<(P, P)> = None;
    for p in rings.flatten() {
        out = Some(match out {
            None => (*p, *p),
            Some((lo, hi)) => (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            ),
        });
    }
    out
}

/// One part's mask in one turn: the grid it covers (holes open or filled), the grid it blocks
/// once placed (grown by the spacing), and its rings' least corner in that turn.
struct Mask {
    quarters: u8,
    cover: Grid,
    block: Grid,
    corner: P,
}

/// The part's regions in a turn, each with its holes (part-in-part) or only its outline.
fn turned_regions(part: &ShapePart, quarters: u8, holes: bool) -> Vec<Vec<Vec<P>>> {
    part.regions
        .iter()
        .map(|region| {
            let rings: Vec<Vec<P>> = region
                .iter()
                .map(|r| r.iter().map(|p| turned(*p, quarters)).collect())
                .collect();
            if holes {
                rings
            } else {
                rings
                    .into_iter()
                    .max_by(|a, b| area2(a).abs().total_cmp(&area2(b).abs()))
                    .into_iter()
                    .collect()
            }
        })
        .collect()
}

fn mask(part: &ShapePart, quarters: u8, c: f64, gap: usize, part_in_part: bool) -> Option<Mask> {
    let filled = turned_regions(part, quarters, false);
    let (lo, hi) = bounds(filled.iter().flatten())?;
    let w = ((hi[0] - lo[0]) / c).floor() as usize + 1;
    let h = ((hi[1] - lo[1]) / c).floor() as usize + 1;
    let mut cover = Grid::new(w, h);
    let shown = if part_in_part {
        turned_regions(part, quarters, true)
    } else {
        filled
    };
    for region in &shown {
        draw(&mut cover, region, lo, c);
    }
    let block = cover.grown(gap);
    Some(Mask {
        quarters,
        cover,
        block,
        corner: lo,
    })
}

/// Lays `parts` out on sheets of `sheet`'s outline. A placement's `x` and `y` are how far the
/// part, turned by its `quarters` about its own origin, moves on the sheet.
pub fn nest_shapes(parts: &[ShapePart], sheet: &ShapeSheet) -> Result<Nest, Invalid> {
    if parts.len() > crate::nest::MAX_PARTS {
        return Err(Invalid("too many parts"));
    }
    if sheet.max_sheets == 0 || sheet.max_sheets > crate::nest::MAX_SHEETS {
        return Err(Invalid("the number of sheets must be 1 to 1000"));
    }
    if !(sheet.frame.is_finite()
        && sheet.frame >= 0.0
        && sheet.spacing.is_finite()
        && sheet.spacing >= 0.0)
    {
        return Err(Invalid(
            "the frame and spacing must be finite, zero or more",
        ));
    }
    let finite = |rings: &[Vec<P>]| {
        rings
            .iter()
            .flatten()
            .all(|p| p[0].is_finite() && p[1].is_finite())
    };
    if !finite(&sheet.rings) || parts.iter().any(|p| p.regions.iter().any(|r| !finite(r))) {
        return Err(Invalid("every point must be finite"));
    }
    let (lo, hi) = bounds(sheet.rings.iter()).ok_or(Invalid("the sheet has no outline"))?;
    let (sw, sh) = (hi[0] - lo[0], hi[1] - lo[1]);
    if !(sw > 0.0 && sh > 0.0) {
        return Err(Invalid("the sheet has no area"));
    }
    // The cell size: fine enough for the smallest part, the grid no larger than MAX_CELLS a side.
    let long = sw.max(sh);
    let smallest = parts
        .iter()
        .filter_map(|p| bounds(p.regions.iter().flatten()))
        .map(|(a, b)| (b[0] - a[0]).max(b[1] - a[1]))
        .filter(|d| *d > 0.0)
        .fold(f64::INFINITY, f64::min);
    let c = (long / MIN_CELLS).min(smallest / 8.0).max(long / MAX_CELLS);
    let (gw, gh) = ((sw / c).floor() as usize, (sh / c).floor() as usize);
    if gw == 0 || gh == 0 {
        return Err(Invalid("the sheet is too small"));
    }
    // The sheet's blocked cells: those whose centre is outside its outline and those an edge of it
    // runs through, grown by the frame.
    let blank = {
        let mut inside = Grid::new(gw, gh);
        fill(&mut inside, &sheet.rings, lo, c);
        let mut blocked = Grid::new(gw, gh);
        draw_edges(&mut blocked, &sheet.rings, lo, c);
        for j in 0..gh {
            for i in 0..gw {
                if !inside.get(i, j) {
                    blocked.set(i, j);
                }
            }
        }
        let frame = (sheet.frame / c).ceil() as usize;
        let mut grown = Grid::new(gw, gh);
        grown.stamp(&blocked.grown(frame), -(frame as isize), -(frame as isize));
        grown
    };
    let gap = (sheet.spacing / c).ceil() as usize;
    // Masks for every part in every allowed turn.
    let masks: Vec<Vec<Mask>> = parts
        .iter()
        .map(|p| {
            p.turns
                .quarters()
                .iter()
                .filter_map(|&q| mask(p, q, c, gap, sheet.part_in_part))
                .collect()
        })
        .collect();
    let area = |p: &ShapePart| {
        p.regions
            .iter()
            .map(|r| r.iter().map(|ring| area2(ring)).sum::<f64>().abs())
            .sum::<f64>()
    };
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|&a, &b| {
        let (pa, pb) = (parts.get(a), parts.get(b));
        let key = |p: Option<&ShapePart>| p.map_or((i32::MIN, 0.0), |p| (p.priority, area(p)));
        let (ka, kb) = (key(pa), key(pb));
        kb.0.cmp(&ka.0).then(kb.1.total_cmp(&ka.1)).then(a.cmp(&b))
    });
    let mut sheets: Vec<Grid> = Vec::new();
    let mut nest = Nest::default();
    for k in order {
        let Some(options) = masks.get(k) else {
            continue;
        };
        // The lowest, then leftmost place on a sheet, over the turns.
        let place = |g: &Grid| -> Option<(usize, usize, usize)> {
            let mut best: Option<(usize, usize, usize)> = None;
            for (t, m) in options.iter().enumerate() {
                if m.cover.w > g.w || m.cover.h > g.h {
                    continue;
                }
                'rows: for py in 0..=g.h - m.cover.h {
                    if best.is_some_and(|(by, _, _)| py > by) {
                        break;
                    }
                    for px in 0..=g.w - m.cover.w {
                        if best.is_some_and(|(by, bx, _)| py == by && px >= bx) {
                            break 'rows;
                        }
                        if g.fits(&m.cover, px, py) {
                            best = Some((py, px, t));
                            break 'rows;
                        }
                    }
                }
            }
            best
        };
        let mut spot = sheets
            .iter()
            .enumerate()
            .find_map(|(n, g)| place(g).map(|s| (n, s)));
        if spot.is_none()
            && sheets.len() < sheet.max_sheets
            && let Some(s) = place(&blank)
        {
            sheets.push(blank.clone());
            spot = Some((sheets.len() - 1, s));
        }
        let Some((n, (py, px, t))) = spot else {
            nest.left.push(k);
            continue;
        };
        let (Some(g), Some(m)) = (sheets.get_mut(n), options.get(t)) else {
            continue;
        };
        let gap = (m.block.w - m.cover.w) / 2;
        g.stamp(
            &m.block,
            px as isize - gap as isize,
            py as isize - gap as isize,
        );
        nest.placed.push(Placement {
            part: k,
            sheet: n,
            x: lo[0] + px as f64 * c - m.corner[0],
            y: lo[1] + py as f64 * c - m.corner[1],
            quarters: m.quarters,
        });
    }
    nest.left.sort_unstable();
    nest.sheets = sheets.len();
    Ok(nest)
}

/// A part placed in a volume of [`nest_shapes_3d`]: (bottom, top, block mask, cell x, cell y).
type Placed = (f64, f64, usize, usize, usize);

/// The 3D true-shape arrangement: parts packed in a volume by their outline in plan and their
/// height, stacked where they fit (each part fills its outline from its base to its top). A
/// placement goes at the lowest height where its outline fits clear of every part it would share
/// heights with (the spacing kept in height too), then lowest and leftmost on the floor plan.
/// Returns the placements as [`nest_shapes`] does, with each one's height above the floor.
pub fn nest_shapes_3d(
    parts: &[ShapePart],
    heights: &[f64],
    sheet: &ShapeSheet,
    height: f64,
) -> Result<crate::nest_box::BoxNest, Invalid> {
    if heights.len() != parts.len() || !heights.iter().all(|h| h.is_finite() && *h > 0.0) {
        return Err(Invalid("every part needs a positive height"));
    }
    if !(height.is_finite() && height > 0.0) {
        return Err(Invalid("the volume's height must be finite and positive"));
    }
    // The sheet is checked as the flat solver checks it.
    nest_shapes(&[], sheet)?;
    let (lo, hi) = bounds(sheet.rings.iter()).ok_or(Invalid("the sheet has no outline"))?;
    let (sw, sh) = (hi[0] - lo[0], hi[1] - lo[1]);
    let long = sw.max(sh);
    let smallest = parts
        .iter()
        .filter_map(|p| bounds(p.regions.iter().flatten()))
        .map(|(a, b)| (b[0] - a[0]).max(b[1] - a[1]))
        .filter(|d| *d > 0.0)
        .fold(f64::INFINITY, f64::min);
    // Coarser than the flat solver: the volume is searched at every height a part could rest at.
    let c = (long / (MIN_CELLS / 2.0))
        .min(smallest / 6.0)
        .max(long / (MAX_CELLS / 2.0));
    let (gw, gh) = ((sw / c).floor() as usize, (sh / c).floor() as usize);
    if gw == 0 || gh == 0 {
        return Err(Invalid("the sheet is too small"));
    }
    let blank = {
        let mut inside = Grid::new(gw, gh);
        fill(&mut inside, &sheet.rings, lo, c);
        let mut blocked = Grid::new(gw, gh);
        draw_edges(&mut blocked, &sheet.rings, lo, c);
        for j in 0..gh {
            for i in 0..gw {
                if !inside.get(i, j) {
                    blocked.set(i, j);
                }
            }
        }
        let frame = (sheet.frame / c).ceil() as usize;
        let mut grown = Grid::new(gw, gh);
        grown.stamp(&blocked.grown(frame), -(frame as isize), -(frame as isize));
        grown
    };
    let gap = (sheet.spacing / c).ceil() as usize;
    let masks: Vec<Vec<Mask>> = parts
        .iter()
        .map(|p| {
            p.turns
                .quarters()
                .iter()
                .filter_map(|&q| mask(p, q, c, gap, sheet.part_in_part))
                .collect()
        })
        .collect();
    let flat_masks: Vec<&Mask> = masks.iter().flatten().collect();
    let volume = |p: (usize, &ShapePart)| {
        p.1.regions
            .iter()
            .map(|r| r.iter().map(|ring| area2(ring)).sum::<f64>().abs())
            .sum::<f64>()
            * heights.get(p.0).copied().unwrap_or(0.0)
    };
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|&a, &b| {
        let key = |i: usize| {
            parts
                .get(i)
                .map_or((i32::MIN, 0.0), |p| (p.priority, volume((i, p))))
        };
        let (ka, kb) = (key(a), key(b));
        kb.0.cmp(&ka.0).then(kb.1.total_cmp(&ka.1)).then(a.cmp(&b))
    });
    // Each volume: its placed parts (`Placed`).
    let mut volumes: Vec<Vec<Placed>> = Vec::new();
    let mut nest = crate::nest_box::BoxNest::default();
    let (floor, ceiling) = (sheet.frame, height - sheet.frame);
    for k in order {
        let (Some(options), Some(&ph)) = (masks.get(k), heights.get(k)) else {
            continue;
        };
        // The lowest place in a volume: candidate heights are the floor and every part's top.
        let place = |placed: &[Placed]| -> Option<(f64, usize, usize, usize)> {
            let mut zs: Vec<f64> = std::iter::once(floor)
                .chain(placed.iter().map(|p| p.1 + sheet.spacing))
                .filter(|z| *z + ph <= ceiling + 1e-9)
                .collect();
            zs.sort_by(f64::total_cmp);
            zs.dedup();
            for z in zs {
                // The floor plan at this height: the sheet's blocked cells and every part whose
                // heights come within the spacing of this one's.
                let mut g = blank.clone();
                for &(b, t, m, px, py) in placed {
                    if b < z + ph + sheet.spacing - 1e-9
                        && z < t + sheet.spacing - 1e-9
                        && let Some(mk) = flat_masks.get(m)
                    {
                        let pad = (mk.block.w - mk.cover.w) / 2;
                        g.stamp(
                            &mk.block,
                            px as isize - pad as isize,
                            py as isize - pad as isize,
                        );
                    }
                }
                let mut best: Option<(usize, usize, usize)> = None;
                for (t, m) in options.iter().enumerate() {
                    if m.cover.w > g.w || m.cover.h > g.h {
                        continue;
                    }
                    'rows: for py in 0..=g.h - m.cover.h {
                        if best.is_some_and(|(by, _, _)| py > by) {
                            break;
                        }
                        for px in 0..=g.w - m.cover.w {
                            if best.is_some_and(|(by, bx, _)| py == by && px >= bx) {
                                break 'rows;
                            }
                            if g.fits(&m.cover, px, py) {
                                best = Some((py, px, t));
                                break 'rows;
                            }
                        }
                    }
                }
                if let Some((py, px, t)) = best {
                    return Some((z, py, px, t));
                }
            }
            None
        };
        let mut spot = volumes
            .iter()
            .enumerate()
            .find_map(|(n, v)| place(v).map(|s| (n, s)));
        if spot.is_none()
            && volumes.len() < sheet.max_sheets
            && let Some(s) = place(&[])
        {
            volumes.push(Vec::new());
            spot = Some((volumes.len() - 1, s));
        }
        let Some((n, (z, py, px, t))) = spot else {
            nest.left.push(k);
            continue;
        };
        let Some(m) = options.get(t) else { continue };
        // The mask's index over every part's masks, in order, for the stamp above.
        let flat: usize = masks.iter().take(k).map(Vec::len).sum::<usize>() + t;
        if let Some(v) = volumes.get_mut(n) {
            v.push((z, z + ph, flat, px, py));
        }
        nest.placed.push(crate::nest_box::BoxPlacement {
            at: Placement {
                part: k,
                sheet: n,
                x: lo[0] + px as f64 * c - m.corner[0],
                y: lo[1] + py as f64 * c - m.corner[1],
                quarters: m.quarters,
            },
            z,
            tip: 0,
        });
    }
    nest.left.sort_unstable();
    nest.volumes = volumes.len();
    Ok(nest)
}

/// The convex hull of `points`, counter-clockwise (an outline for a part's curved face, which
/// covers wherever the face reaches between its edges). Fewer than three distinct points give
/// those points.
pub fn hull(points: &[P]) -> Vec<P> {
    let mut pts: Vec<P> = points
        .iter()
        .copied()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: P, a: P, b: P| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut out: Vec<P> = Vec::with_capacity(2 * pts.len());
    for pass in [pts.clone(), pts.iter().rev().copied().collect()] {
        let start = out.len();
        for p in pass {
            while out.len() >= start + 2 {
                let (Some(&a), Some(&b)) = (out.get(out.len() - 2), out.last()) else {
                    break;
                };
                if cross(a, b, p) <= 0.0 {
                    out.pop();
                } else {
                    break;
                }
            }
            out.push(p);
        }
        out.pop();
    }
    out
}

#[cfg(test)]
#[path = "nest_shape_tests.rs"]
mod tests;
