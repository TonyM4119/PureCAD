//! Packing parts in a box-shaped volume by their bounding boxes (3D arrangement), as a 3D
//! printer's build volume is filled: each part a width (x), length (y) and height (z) as it stands,
//! turned only about the vertical by quarter turns.
//!
//! The method is an extreme-point packing: a part goes at the candidate corner that is lowest, then
//! nearest the front (least y), then leftmost (least x) where it fits, in any allowed turn, on the
//! first volume that has room, taking a new volume when none has. Every placed part adds the corners
//! just past it along x, y and z as candidates. Parts go in by priority (highest first), then
//! largest volume first, then input order, so the same input always gives the same layout.
//!
//! `spacing` is kept between any two parts and `frame` between a part and the volume's sides and
//! floor (and its top). A part that fits nowhere is left out and listed in [`BoxNest::left`].

use crate::nest::{Invalid, Placement, Turns};

/// One part to place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxPart {
    /// Its size along x, unturned.
    pub width: f64,
    /// Its size along y, unturned.
    pub length: f64,
    /// Its height.
    pub height: f64,
    /// The turns it may take about the vertical.
    pub turns: Turns,
    /// Higher goes first.
    pub priority: i32,
    /// It may also be laid on its side: a quarter turn about x or y before the turn about the
    /// vertical.
    pub tip: bool,
}

/// The volumes parts go in: all the same size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// Its size along x.
    pub width: f64,
    /// Its size along y.
    pub length: f64,
    /// Its height.
    pub height: f64,
    /// Kept clear inside its sides, floor and top.
    pub frame: f64,
    /// Kept clear between parts.
    pub spacing: f64,
    /// The most volumes to use (1 or more).
    pub max_volumes: usize,
}

/// Where one part goes in a volume: [`Placement`] with its height above the floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxPlacement {
    /// The part's least corner on the floor plan, its volume and turn.
    pub at: Placement,
    /// The height of its least corner above the volume's floor.
    pub z: f64,
    /// How it was laid before its turn about the vertical: 0 as it stands, 1 a quarter turn about
    /// x (its length and height swap), 2 a quarter turn about y (its width and height swap).
    pub tip: u8,
}

/// The arrangement in volumes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoxNest {
    /// The parts placed, in the order they went in.
    pub placed: Vec<BoxPlacement>,
    /// The parts that fit nowhere, by input index, ascending.
    pub left: Vec<usize>,
    /// How many volumes were used.
    pub volumes: usize,
}

/// A placed box: least and greatest corners.
#[derive(Clone, Copy, Debug)]
struct Cell {
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Cell {
    /// Whether two boxes come nearer than `gap` along every axis at once (overlap, with the gap).
    fn clashes(&self, o: &Cell, gap: f64) -> bool {
        (0..3).all(|k| {
            let (a, b) = (
                self.lo.get(k).zip(self.hi.get(k)),
                o.lo.get(k).zip(o.hi.get(k)),
            );
            match (a, b) {
                (Some((alo, ahi)), Some((blo, bhi))) => {
                    *alo < bhi + gap - 1e-9 && *blo < ahi + gap - 1e-9
                }
                _ => false,
            }
        })
    }
}

/// One volume being filled: its parts and its candidate corners.
#[derive(Clone, Debug, Default)]
struct Space {
    cells: Vec<Cell>,
    points: Vec<[f64; 3]>,
}

/// Packs `parts` in volumes of `volume`'s size.
pub fn nest_boxes(parts: &[BoxPart], volume: &Volume) -> Result<BoxNest, Invalid> {
    if parts.len() > crate::nest::MAX_PARTS {
        return Err(Invalid("too many parts"));
    }
    if volume.max_volumes == 0 || volume.max_volumes > crate::nest::MAX_SHEETS {
        return Err(Invalid("the number of volumes must be 1 to 1000"));
    }
    let sizes = [volume.width, volume.length, volume.height];
    if !sizes.iter().all(|v| v.is_finite() && *v > 0.0) {
        return Err(Invalid("the volume's sizes must be finite and positive"));
    }
    if !(volume.frame.is_finite()
        && volume.frame >= 0.0
        && volume.spacing.is_finite()
        && volume.spacing >= 0.0)
    {
        return Err(Invalid(
            "the frame and spacing must be finite, zero or more",
        ));
    }
    if !parts.iter().all(|p| {
        [p.width, p.length, p.height]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
    }) {
        return Err(Invalid("every part's sizes must be finite and positive"));
    }
    let f = volume.frame;
    let top = [volume.width - f, volume.length - f, volume.height - f];
    let mut order: Vec<usize> = (0..parts.len()).collect();
    let vol = |p: &BoxPart| p.width * p.length * p.height;
    order.sort_by(|&a, &b| {
        let key = |i: usize| {
            parts
                .get(i)
                .map_or((i32::MIN, 0.0), |p| (p.priority, vol(p)))
        };
        let (ka, kb) = (key(a), key(b));
        kb.0.cmp(&ka.0).then(kb.1.total_cmp(&ka.1)).then(a.cmp(&b))
    });
    let fresh = || Space {
        cells: Vec::new(),
        points: vec![[f, f, f]],
    };
    let mut spaces: Vec<Space> = Vec::new();
    let mut nest = BoxNest::default();
    for k in order {
        let Some(p) = parts.get(k) else { continue };
        // The best corner in a space: lowest, then front, then left, over the turns.
        let place = |sp: &Space| -> Option<([f64; 3], u8, [f64; 3], u8)> {
            let mut best: Option<([f64; 3], u8, [f64; 3], u8)> = None;
            // A tip about x swaps its length and height; about y, its width and height.
            let upright = [(0_u8, [p.width, p.length, p.height])];
            let tipped = [
                (0_u8, [p.width, p.length, p.height]),
                (1, [p.width, p.height, p.length]),
                (2, [p.height, p.length, p.width]),
            ];
            let tips: &[(u8, [f64; 3])] = if p.tip { &tipped } else { &upright };
            for &(tip, [w, l, h]) in tips {
                for &q in p.turns.quarters() {
                    let size = if q % 2 == 1 { [l, w, h] } else { [w, l, h] };
                    for at in &sp.points {
                        let hi = [at[0] + size[0], at[1] + size[1], at[2] + size[2]];
                        if (0..3).any(|i| {
                            hi.get(i)
                                .zip(top.get(i))
                                .is_some_and(|(h, t)| *h > t + 1e-9)
                        }) {
                            continue;
                        }
                        let cell = Cell { lo: *at, hi };
                        if sp.cells.iter().any(|c| c.clashes(&cell, volume.spacing)) {
                            continue;
                        }
                        let key = [at[2], at[1], at[0]];
                        if best.is_none_or(|(b, _, _, _)| key < [b[2], b[1], b[0]]) {
                            best = Some((*at, q, size, tip));
                        }
                    }
                }
            }
            best
        };
        let mut spot = spaces
            .iter()
            .enumerate()
            .find_map(|(n, sp)| place(sp).map(|s| (n, s)));
        if spot.is_none() && spaces.len() < volume.max_volumes {
            let sp = fresh();
            if let Some(s) = place(&sp) {
                spaces.push(sp);
                spot = Some((spaces.len() - 1, s));
            }
        }
        let Some((n, (at, quarters, size, tip))) = spot else {
            nest.left.push(k);
            continue;
        };
        let Some(sp) = spaces.get_mut(n) else {
            continue;
        };
        let s = volume.spacing;
        sp.cells.push(Cell {
            lo: at,
            hi: [at[0] + size[0], at[1] + size[1], at[2] + size[2]],
        });
        sp.points.retain(|q| *q != at);
        sp.points.extend([
            [at[0] + size[0] + s, at[1], at[2]],
            [at[0], at[1] + size[1] + s, at[2]],
            [at[0], at[1], at[2] + size[2] + s],
        ]);
        nest.placed.push(BoxPlacement {
            at: Placement {
                part: k,
                sheet: n,
                x: at[0],
                y: at[1],
                quarters,
            },
            z: at[2],
            tip,
        });
    }
    nest.left.sort_unstable();
    nest.volumes = spaces.len();
    Ok(nest)
}

#[cfg(test)]
#[path = "nest_box_tests.rs"]
mod tests;
