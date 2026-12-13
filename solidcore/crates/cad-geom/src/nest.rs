//! Laying parts out flat on sheets by their bounding rectangles: the 2D rectangular arrangement
//! (a part's footprint is its box on the sheet). Each part is a width (along the sheet's x) and a
//! length (along its y) as it lies unturned; the result says on which sheet each part goes, where
//! its footprint's least corner lands, and by how many quarter turns it is turned.
//!
//! The method is a maximal-rectangles packing: each sheet keeps the free rectangles left between
//! the placed parts (overlapping each other), and a part goes into the free rectangle it fits most
//! tightly on its shorter leftover side, on the first sheet that has room, taking a new sheet when
//! none has. Parts go in by priority (highest first), then largest area first, then input order,
//! so the same input always gives the same layout.
//!
//! - `spacing` is kept between any two parts, and `frame` between a part and the sheet's edge.
//! - A part that fits no sheet, or would need more sheets than allowed, is left out and listed in
//!   [`Nest::left`]; the others are still placed.
//! - Every size must be finite; part sizes positive, sheet sizes positive, frame and spacing zero
//!   or more. At most [`MAX_PARTS`] parts and [`MAX_SHEETS`] sheets.

/// The most parts one arrangement may hold.
pub const MAX_PARTS: usize = 10_000;
/// The most sheets one arrangement may use.
pub const MAX_SHEETS: usize = 1_000;

/// Why an arrangement could not be worked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "arrange: {}", self.0)
    }
}

impl std::error::Error for Invalid {}

/// The turns a part may take on the sheet, about the sheet's normal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Turns {
    /// Any quarter turn.
    #[default]
    All,
    /// As it lies only.
    None,
    /// As it lies or a half turn.
    HalfOnly,
    /// A quarter or three quarter turn only.
    QuarterOnly,
}

impl Turns {
    /// The quarter turns allowed, in the order they are tried.
    pub(crate) fn quarters(self) -> &'static [u8] {
        match self {
            Turns::All => &[0, 1, 2, 3],
            Turns::None => &[0],
            Turns::HalfOnly => &[0, 2],
            Turns::QuarterOnly => &[1, 3],
        }
    }
}

/// One part to place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// Its size along the sheet's x, unturned.
    pub width: f64,
    /// Its size along the sheet's y, unturned.
    pub length: f64,
    /// The turns it may take.
    pub turns: Turns,
    /// Higher goes first.
    pub priority: i32,
}

/// The sheets parts go on: all the same size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    /// Its size along x.
    pub width: f64,
    /// Its size along y.
    pub length: f64,
    /// Kept clear round the sheet's edge.
    pub frame: f64,
    /// Kept clear between parts.
    pub spacing: f64,
    /// The most sheets to use (1 or more).
    pub max_sheets: usize,
}

/// Where one part goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The part's index in the input.
    pub part: usize,
    /// Which sheet, from 0.
    pub sheet: usize,
    /// The least corner of its footprint on the sheet (the sheet's least corner is 0, 0).
    pub x: f64,
    /// As `x`, along y.
    pub y: f64,
    /// Quarter turns about the sheet's normal, counter-clockwise seen from above (0 to 3).
    pub quarters: u8,
}

/// The arrangement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nest {
    /// The parts placed, in the order they went in.
    pub placed: Vec<Placement>,
    /// The parts that fit nowhere, by input index, ascending.
    pub left: Vec<usize>,
    /// How many sheets were used.
    pub sheets: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn contains(&self, o: &Rect) -> bool {
        o.x >= self.x
            && o.y >= self.y
            && o.x + o.w <= self.x + self.w
            && o.y + o.h <= self.y + self.h
    }
    fn overlaps(&self, o: &Rect) -> bool {
        o.x < self.x + self.w && self.x < o.x + o.w && o.y < self.y + self.h && self.y < o.y + o.h
    }
}

/// The free rectangles of one sheet.
struct Free(Vec<Rect>);

impl Free {
    /// The best spot for a `w` by `h` footprint: (short leftover, long leftover, x, y).
    fn best(&self, w: f64, h: f64) -> Option<(f64, f64, f64, f64)> {
        let mut best: Option<(f64, f64, f64, f64)> = None;
        for r in &self.0 {
            if w <= r.w && h <= r.h {
                let (a, b) = ((r.w - w).abs(), (r.h - h).abs());
                let key = (a.min(b), a.max(b), r.x, r.y);
                if best.is_none_or(|k| (key.0, key.1, key.3, key.2) < (k.0, k.1, k.3, k.2)) {
                    best = Some(key);
                }
            }
        }
        best
    }

    /// Takes `used` out of the free rectangles.
    fn take(&mut self, used: &Rect) {
        let mut next = Vec::with_capacity(self.0.len() + 4);
        for r in &self.0 {
            if !r.overlaps(used) {
                next.push(*r);
                continue;
            }
            if used.x > r.x {
                next.push(Rect {
                    x: r.x,
                    y: r.y,
                    w: used.x - r.x,
                    h: r.h,
                });
            }
            if used.x + used.w < r.x + r.w {
                next.push(Rect {
                    x: used.x + used.w,
                    y: r.y,
                    w: r.x + r.w - (used.x + used.w),
                    h: r.h,
                });
            }
            if used.y > r.y {
                next.push(Rect {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: used.y - r.y,
                });
            }
            if used.y + used.h < r.y + r.h {
                next.push(Rect {
                    x: r.x,
                    y: used.y + used.h,
                    w: r.w,
                    h: r.y + r.h - (used.y + used.h),
                });
            }
        }
        // Drop rectangles inside others (keeping the first of two equal ones).
        let mut kept: Vec<Rect> = Vec::with_capacity(next.len());
        for (i, r) in next.iter().enumerate() {
            let inside = next
                .iter()
                .enumerate()
                .any(|(j, o)| j != i && o.contains(r) && (o != r || j < i));
            if !inside && r.w > 0.0 && r.h > 0.0 {
                kept.push(*r);
            }
        }
        self.0 = kept;
    }
}

fn finite(v: f64) -> bool {
    v.is_finite()
}

/// Lays `parts` out on sheets of `sheet`'s size.
pub fn nest_rectangles(parts: &[Part], sheet: &Sheet) -> Result<Nest, Invalid> {
    if parts.len() > MAX_PARTS {
        return Err(Invalid("too many parts"));
    }
    if !(finite(sheet.width) && finite(sheet.length) && sheet.width > 0.0 && sheet.length > 0.0) {
        return Err(Invalid("the sheet's width and length must be positive"));
    }
    if !(finite(sheet.frame) && sheet.frame >= 0.0 && finite(sheet.spacing) && sheet.spacing >= 0.0)
    {
        return Err(Invalid("the frame and spacing must be zero or more"));
    }
    if sheet.max_sheets == 0 || sheet.max_sheets > MAX_SHEETS {
        return Err(Invalid("the number of sheets must be 1 to 1000"));
    }
    if parts
        .iter()
        .any(|p| !(finite(p.width) && finite(p.length) && p.width > 0.0 && p.length > 0.0))
    {
        return Err(Invalid("every part's width and length must be positive"));
    }
    // Each footprint grows by the spacing on its high sides, and the usable area by the same
    // amount, so parts keep `spacing` between them and `frame` from the edge.
    let s = sheet.spacing;
    let usable = Rect {
        x: 0.0,
        y: 0.0,
        w: sheet.width - 2.0 * sheet.frame + s,
        h: sheet.length - 2.0 * sheet.frame + s,
    };
    let mut order: Vec<(usize, &Part)> = parts.iter().enumerate().collect();
    order.sort_by(|&(a, pa), &(b, pb)| {
        pb.priority
            .cmp(&pa.priority)
            .then((pb.width * pb.length).total_cmp(&(pa.width * pa.length)))
            .then(a.cmp(&b))
    });
    let mut sheets: Vec<Free> = Vec::new();
    let mut nest = Nest::default();
    for (i, &p) in order {
        let fits = |free: &Free| -> Option<(f64, f64, f64, f64, u8)> {
            let mut best: Option<(f64, f64, f64, f64, u8)> = None;
            for &q in p.turns.quarters() {
                let (w, h) = if q % 2 == 0 {
                    (p.width, p.length)
                } else {
                    (p.length, p.width)
                };
                if let Some((a, b, x, y)) = free.best(w + s, h + s)
                    && best.is_none_or(|k| (a, b) < (k.0, k.1))
                {
                    best = Some((a, b, x, y, q));
                }
            }
            best
        };
        let mut spot = sheets
            .iter()
            .enumerate()
            .find_map(|(n, f)| fits(f).map(|k| (n, k)));
        if spot.is_none() && sheets.len() < sheet.max_sheets {
            let fresh = Free(if usable.w > 0.0 && usable.h > 0.0 {
                vec![usable]
            } else {
                Vec::new()
            });
            if let Some(k) = fits(&fresh) {
                sheets.push(fresh);
                spot = Some((sheets.len() - 1, k));
            }
        }
        let Some((n, (_, _, x, y, q))) = spot else {
            nest.left.push(i);
            continue;
        };
        let (w, h) = if q % 2 == 0 {
            (p.width, p.length)
        } else {
            (p.length, p.width)
        };
        if let Some(free) = sheets.get_mut(n) {
            free.take(&Rect {
                x,
                y,
                w: w + s,
                h: h + s,
            });
        }
        nest.placed.push(Placement {
            part: i,
            sheet: n,
            x: x + sheet.frame,
            y: y + sheet.frame,
            quarters: q,
        });
    }
    nest.left.sort_unstable();
    nest.sheets = sheets.len();
    Ok(nest)
}

#[cfg(test)]
#[path = "nest_tests.rs"]
mod tests;
