// SPDX-License-Identifier: MIT
//! A milling machine's rotary axes and the angles that point its tool along an operation's tool
//! orientation (PureCAD's CAM roadmap, phase 6, 3+2 indexed machining).
//!
//! The setup's work axes are the machine's linear axes with every rotary axis at zero. Each
//! rotary axis turns about one of them: A about X, B about Y, C about Z. It is carried by the
//! table (it turns the part) or by the head (it turns the tool). Its positive way is the right
//! hand's about its axis for what it carries: a table axis at +10 has turned the table (and the
//! part on it) 10 degrees by the right-hand rule, a head axis at +10 has turned the spindle so.
//! `reversed` turns that round for a machine whose positive way is the other (the G-code's
//! number is then the negative of the angle above).
//!
//! The axes are listed from the machine's frame outward: a table axis that carries another table
//! axis (a trunnion's tilt under its rotary table) comes before it, a head axis that carries
//! another head axis (a head's C over its B) before it. Two axes make a five-axis machine:
//! table-table, head-table or head-head; one makes an indexing fourth axis.
//!
//! [`Kinematics::solve`] gives the axes' angles for a tool direction (in the setup's work
//! coordinates, from the tip up the tool): every solution within the limits, the one with the
//! least tilt first, or why there is none.

use serde::{Deserialize, Serialize};

use crate::CamError;
use crate::toolpath::P3;

/// The farthest a rotary axis's limit may be (degrees): a continuous axis takes a large range.
pub const MAX_LIMIT: f64 = 100_000.0;

/// A rotary axis's letter, and the linear axis it turns about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RotaryName {
    /// About X.
    A,
    /// About Y.
    B,
    /// About Z.
    C,
}

impl RotaryName {
    /// The linear axis it turns about: 0 X, 1 Y, 2 Z.
    pub fn about(self) -> usize {
        match self {
            RotaryName::A => 0,
            RotaryName::B => 1,
            RotaryName::C => 2,
        }
    }

    pub fn letter(self) -> &'static str {
        match self {
            RotaryName::A => "A",
            RotaryName::B => "B",
            RotaryName::C => "C",
        }
    }

    /// Whether it tilts the tool against the table (about X or Y) rather than turns about the
    /// tool's usual axis.
    pub fn tilts(self) -> bool {
        self != RotaryName::C
    }
}

/// What a rotary axis turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Carrier {
    /// The table, with the part.
    #[default]
    Table,
    /// The head, with the spindle and the tool.
    Head,
}

/// One rotary axis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RotaryAxis {
    pub name: RotaryName,
    #[serde(default)]
    pub on: Carrier,
    /// Its travel (degrees, as the G-code writes it).
    pub min: f64,
    pub max: f64,
    /// Its positive way is against the right hand's (see the module's notes).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reversed: bool,
}

/// A machine's rotary axes, from its frame outward.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kinematics {
    pub axes: Vec<RotaryAxis>,
}

/// The kind of five-axis machine the axes make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// One rotary axis: a fourth axis that indexes.
    FourthAxis,
    /// Both turn the table (a trunnion).
    TableTable,
    /// One turns the head, one the table.
    HeadTable,
    /// Both turn the head.
    HeadHead,
}

/// Angles for each axis, in the order of [`Kinematics::axes`] (degrees, as the G-code writes
/// them).
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    pub angles: Vec<f64>,
}

/// A rotation of `deg` degrees about linear axis `k` (0 X, 1 Y, 2 Z), by the right hand, as a
/// row-major matrix.
pub fn rotation(k: usize, deg: f64) -> [[f64; 3]; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    match k {
        0 => [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]],
        1 => [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]],
        _ => [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// `a b`.
pub fn mat_mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j]))
}

/// `m v`.
pub fn mat_vec(m: &[[f64; 3]; 3], v: P3) -> P3 {
    std::array::from_fn(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

const IDENTITY: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// The angle (degrees) that turns `from` onto `to` about linear axis `k`, both seen across that
/// axis; 0 when `from` has nothing across it (it runs along the axis: any angle does).
fn angle_about(k: usize, from: P3, to: P3) -> f64 {
    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
    let (fi, fj, ti, tj) = (from[i], from[j], to[i], to[j]);
    if fi.hypot(fj) < 1e-9 || ti.hypot(tj) < 1e-9 {
        return 0.0;
    }
    // About axis k, the plane (i, j) turns from i toward j.
    let sin = fi * tj - fj * ti;
    let cos = fi * ti + fj * tj;
    sin.atan2(cos).to_degrees()
}

/// The directions `u` with `u[a] = v[a]` and `u[b] = w[b]` (a ≠ b): where the cone `v` sweeps
/// about axis `a` meets the one `w` sweeps about axis `b`. None, one or two of them.
fn meeting(a: usize, v: P3, b: usize, w: P3) -> Vec<P3> {
    let c = 3 - a - b;
    let rest = 1.0 - v[a] * v[a] - w[b] * w[b];
    if rest < -1e-9 {
        return Vec::new();
    }
    let h = rest.max(0.0).sqrt();
    let mut u = [0.0; 3];
    u[a] = v[a];
    u[b] = w[b];
    let mut out = Vec::new();
    for sign in [1.0, -1.0] {
        let mut d = u;
        d[c] = sign * h;
        if !out.iter().any(|o: &P3| (0..3).all(|k| (o[k] - d[k]).abs() < 1e-12)) {
            out.push(d);
        }
    }
    out
}

fn unit(v: P3) -> Option<P3> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (n.is_finite() && n > 1e-9).then(|| [v[0] / n, v[1] / n, v[2] / n])
}

impl Kinematics {
    /// Checked: one or two axes, each with finite limits within [`MAX_LIMIT`] and its minimum
    /// not above its maximum, two axes about different linear axes.
    pub fn validate(&self) -> Result<Layout, CamError> {
        for a in &self.axes {
            if !(a.min.is_finite() && a.max.is_finite() && a.min.abs() <= MAX_LIMIT && a.max.abs() <= MAX_LIMIT) {
                return Err(CamError::new(format!("The {} axis's limits must be numbers within {MAX_LIMIT} degrees.", a.name.letter())));
            }
            if a.min > a.max {
                return Err(CamError::new(format!("The {} axis's lowest angle is above its highest.", a.name.letter())));
            }
        }
        match self.axes.as_slice() {
            [_] => Ok(Layout::FourthAxis),
            [p, q] => {
                if p.name == q.name {
                    return Err(CamError::new(format!("The machine has two {} axes; its rotary axes turn about different axes.", p.name.letter())));
                }
                Ok(match (p.on, q.on) {
                    (Carrier::Table, Carrier::Table) => Layout::TableTable,
                    (Carrier::Head, Carrier::Head) => Layout::HeadHead,
                    _ => Layout::HeadTable,
                })
            }
            [] => Err(CamError::new("The machine has no rotary axes.")),
            _ => Err(CamError::new("A machine has at most two rotary axes here.")),
        }
    }

    /// The table's turn at these angles (row-major; a part point `p` is at `table(angles) p` in
    /// the machine), the outer axis's turn applied last.
    pub fn table(&self, angles: &[f64]) -> [[f64; 3]; 3] {
        let mut m = IDENTITY;
        for (a, &deg) in self.axes.iter().zip(angles) {
            if a.on == Carrier::Table {
                m = mat_mul(&m, &rotation(a.name.about(), signed(a, deg)));
            }
        }
        m
    }

    /// The head's turn at these angles (row-major; the tool's direction in the machine is
    /// `head(angles) Z`).
    pub fn head(&self, angles: &[f64]) -> [[f64; 3]; 3] {
        let mut m = IDENTITY;
        for (a, &deg) in self.axes.iter().zip(angles) {
            if a.on == Carrier::Head {
                m = mat_mul(&m, &rotation(a.name.about(), signed(a, deg)));
            }
        }
        m
    }

    /// The tool's direction in the part (the setup's work coordinates) at these angles.
    pub fn tool_direction(&self, angles: &[f64]) -> P3 {
        let t = self.table(angles);
        let h = mat_vec(&self.head(angles), [0.0, 0.0, 1.0]);
        // The table's turn undone: its inverse is its transpose.
        std::array::from_fn(|i| t[0][i] * h[0] + t[1][i] * h[1] + t[2][i] * h[2])
    }

    /// Every set of angles within the limits that points the tool along `tool` (setup work
    /// coordinates, tip to spindle), the least tilt first: the smallest turn of the axes that
    /// tilt (A, B), then the smallest of the others (C), then the lower angles. Refused in words when the machine
    /// cannot point its tool that way, or only beyond its limits.
    pub fn solve(&self, tool: P3) -> Result<Vec<Solution>, CamError> {
        let layout = self.validate()?;
        let t = unit(tool).ok_or_else(|| CamError::new("The tool orientation has no direction."))?;
        let z = [0.0, 0.0, 1.0];
        // Raw angles (by the right hand, for what each axis carries), before limits and turns.
        let raw: Vec<Vec<f64>> = match (layout, self.axes.as_slice()) {
            (Layout::FourthAxis, [a]) => {
                let k = a.name.about();
                // The table turns the part's tool direction onto Z; the head turns Z onto it.
                let (from, to) = if a.on == Carrier::Table { (t, z) } else { (z, t) };
                if (from[k] - to[k]).abs() > 1e-9 { Vec::new() } else { vec![vec![angle_about(k, from, to)]] }
            }
            (_, [p, q]) => {
                let (pk, qk) = (p.name.about(), q.name.about());
                let mut out = Vec::new();
                match layout {
                    // T(p) T(q) t = Z: T(q) t = T(p)^-1 Z.
                    Layout::TableTable => {
                        for u in meeting(pk, z, qk, t) {
                            out.push(vec![-angle_about(pk, z, u), angle_about(qk, t, u)]);
                        }
                    }
                    // H(p) H(q) Z = t: H(p)^-1 t = H(q) Z.
                    Layout::HeadHead => {
                        for u in meeting(pk, t, qk, z) {
                            out.push(vec![-angle_about(pk, t, u), angle_about(qk, z, u)]);
                        }
                    }
                    // T(table) t = H(head) Z.
                    _ => {
                        let (head, table) = if p.on == Carrier::Head { (0, 1) } else { (1, 0) };
                        let (hk, tk) = if head == 0 { (pk, qk) } else { (qk, pk) };
                        for u in meeting(hk, z, tk, t) {
                            let mut angles = vec![0.0; 2];
                            angles[head] = angle_about(hk, z, u);
                            angles[table] = angle_about(tk, t, u);
                            out.push(angles);
                        }
                    }
                }
                out
            }
            _ => Vec::new(),
        };
        if raw.is_empty() {
            let letters: Vec<&str> = self.axes.iter().map(|a| a.name.letter()).collect();
            return Err(CamError::new(format!(
                "The machine's {} cannot point the tool along ({}): pick an orientation its rotary axes reach.",
                letters.join(" and "),
                direction_text(t)
            )));
        }
        let mut found: Vec<Solution> = Vec::new();
        let mut nearest: Option<(f64, String)> = None;
        for r in &raw {
            // As the G-code writes them, then every whole turn within the limits.
            let base: Vec<f64> = self.axes.iter().zip(r).map(|(a, &deg)| signed(a, deg)).collect();
            let choices: Vec<Vec<f64>> = self
                .axes
                .iter()
                .zip(&base)
                .map(|(a, &deg)| {
                    let lo = ((a.min - deg) / 360.0 - 1e-9).ceil();
                    let hi = ((a.max - deg) / 360.0 + 1e-9).floor();
                    // At most a few turns either way are worth trying.
                    let (lo, hi) = (lo.max(-4.0), hi.min(4.0));
                    let mut v = Vec::new();
                    let mut k = lo;
                    while k <= hi {
                        v.push(clean(deg + 360.0 * k));
                        k += 1.0;
                    }
                    if v.is_empty() {
                        // How far beyond its travel this angle is, for the message.
                        let beyond = (a.min - deg).max(deg - a.max);
                        if nearest.as_ref().is_none_or(|(b, _)| beyond < *b) {
                            nearest = Some((
                                beyond,
                                format!(
                                    "it needs {} at {} but {} goes from {} to {}",
                                    a.name.letter(),
                                    crate::post::number(clean(deg), 3),
                                    a.name.letter(),
                                    crate::post::number(a.min, 3),
                                    crate::post::number(a.max, 3)
                                ),
                            ));
                        }
                    }
                    v
                })
                .collect();
            let mut combos: Vec<Vec<f64>> = vec![Vec::new()];
            for c in &choices {
                combos = combos.iter().flat_map(|done| c.iter().map(move |&v| [done.as_slice(), &[v]].concat())).collect();
            }
            for angles in combos {
                if !found.iter().any(|s| s.angles.iter().zip(&angles).all(|(x, y)| (x - y).abs() < 1e-6)) {
                    found.push(Solution { angles });
                }
            }
        }
        if found.is_empty() {
            let why = nearest.map(|(_, w)| w).unwrap_or_default();
            return Err(CamError::new(format!("The tool orientation ({}) is beyond the machine's rotary limits: {why}.", direction_text(t))));
        }
        let cost = |s: &Solution| -> (f64, f64) {
            let mut tilt = 0.0;
            let mut turn = 0.0;
            for (a, v) in self.axes.iter().zip(&s.angles) {
                if a.name.tilts() {
                    tilt += v.abs();
                } else {
                    turn += v.abs();
                }
            }
            (tilt, turn)
        };
        found.sort_by(|x, y| {
            let (a, b) = (cost(x), cost(y));
            let near = |p: f64, q: f64| (p - q).abs() < 1e-6;
            if near(a.0, b.0) {
                if near(a.1, b.1) {
                    // Equal turns: the lower angles first, so the choice never depends on the order
                    // the solutions were found in.
                    x.angles.iter().zip(&y.angles).map(|(p, q)| p.total_cmp(q)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
                } else {
                    a.1.total_cmp(&b.1)
                }
            } else {
                a.0.total_cmp(&b.0)
            }
        });
        Ok(found)
    }

    /// The best angles for `tool` ([`Kinematics::solve`]'s first).
    pub fn best(&self, tool: P3) -> Result<Solution, CamError> {
        self.solve(tool)?.into_iter().next().ok_or_else(|| CamError::new("The machine cannot point the tool that way."))
    }
}

/// The angle by the right hand for a G-code angle, or back: the same unless the axis is reversed.
fn signed(a: &RotaryAxis, deg: f64) -> f64 {
    if a.reversed { -deg } else { deg }
}

/// The rounding noise of the trigonometry taken off: within 1e-9 of a whole thousandth of a
/// degree it is that, and never -0.
fn clean(d: f64) -> f64 {
    let r = (d * 1000.0).round() / 1000.0;
    let v = if (d - r).abs() < 1e-9 { r } else { d };
    if v == 0.0 { 0.0 } else { v }
}

fn direction_text(t: P3) -> String {
    t.iter().map(|v| crate::post::number(*v, 4)).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
#[path = "kinematics_tests.rs"]
mod tests;
