// SPDX-License-Identifier: MIT
//! Programs for laser, plasma and waterjet cutters: a generic plasma post
//! with torch height control (THC), and a generic laser and a generic
//! waterjet post. Written from general CNC cutting practice; no vendor's
//! post is copied.
//!
//! Each cut: across to the pierce at the clearance height, down to the
//! pierce height, the torch (beam, jet) on, the pierce time as a dwell
//! (G4), down to the cut height, the controller's kerf compensation on
//! (G41) when the operation asks for it, the lead in, the height control
//! on, the outline, the height control off, the lead out, the
//! compensation off (G40), the torch off and up to the clearance height.
//! Small holes are cut with the height control off: they are cut slower,
//! and the arc voltage the control follows rises as the torch slows.
//!
//! The moves are written by the mill posts' [`Output`], so arcs, units,
//! line numbers and comments behave the same.

use serde::{Deserialize, Serialize};

use super::{Compensation, CuttingKind, CuttingTool, PlannedCut};
use crate::CamError;
use crate::post::{CommentStyle, EXPERIMENTAL_NOTICE, Output, PostSettings, Units};
use crate::toolpath::{Move, P3};

/// The M-codes that switch the torch, beam or jet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TorchCodes {
    /// On with M3, off with M5 (the spindle's codes).
    #[default]
    M3M5,
    /// On with M07, off with M08.
    M7M8,
}

impl TorchCodes {
    pub const ALL: &[TorchCodes] = &[TorchCodes::M3M5, TorchCodes::M7M8];

    pub fn id(self) -> &'static str {
        match self {
            TorchCodes::M3M5 => "m3_m5",
            TorchCodes::M7M8 => "m7_m8",
        }
    }

    pub fn from_id(id: &str) -> Option<TorchCodes> {
        TorchCodes::ALL.iter().copied().find(|c| c.id() == id)
    }
}

fn yes() -> bool {
    true
}

fn thc_on() -> String {
    "M64 P0".into()
}

fn thc_off() -> String {
    "M65 P0".into()
}

fn s_max() -> f64 {
    1000.0
}

/// The choices of one cutting post run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CuttingPostSettings {
    #[serde(default)]
    pub units: Units,
    /// Arcs as G2 and G3; off: short lines.
    #[serde(default = "yes")]
    pub arcs: bool,
    #[serde(default)]
    pub line_numbers: bool,
    #[serde(default = "yes")]
    pub comments: bool,
    #[serde(default)]
    pub torch: TorchCodes,
    /// Plasma: the torch height control on while it cuts.
    #[serde(default = "yes")]
    pub thc: bool,
    /// The lines that turn the height control on and off (by default a
    /// digital output, M64 and M65 P0: set them to the machine's).
    #[serde(default = "thc_on")]
    pub thc_on: String,
    #[serde(default = "thc_off")]
    pub thc_off: String,
    /// Z moves for the pierce, cut and clearance heights; off for a
    /// machine whose controller sets the heights itself.
    #[serde(default = "yes")]
    pub z_moves: bool,
    /// The dwell's P word in milliseconds rather than seconds.
    #[serde(default)]
    pub dwell_milliseconds: bool,
    /// Laser: the S word at full power.
    #[serde(default = "s_max")]
    pub laser_s_max: f64,
}

impl Default for CuttingPostSettings {
    fn default() -> Self {
        CuttingPostSettings {
            units: Units::Millimetres,
            arcs: true,
            line_numbers: false,
            comments: true,
            torch: TorchCodes::M3M5,
            thc: true,
            thc_on: thc_on(),
            thc_off: thc_off(),
            z_moves: true,
            dwell_milliseconds: false,
            laser_s_max: s_max(),
        }
    }
}

/// A machine code written as it is: letters, digits, spaces, dots and
/// minus signs only, so nothing else gets into the program.
fn code_ok(code: &str) -> bool {
    let c = code.trim();
    !c.is_empty() && c.len() <= 32 && c.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '.' | '-'))
}

impl CuttingPostSettings {
    pub fn validate(&self) -> Result<(), CamError> {
        if !(code_ok(&self.thc_on) && code_ok(&self.thc_off)) {
            return Err(CamError::new("The height control codes may hold only letters, digits, spaces, dots and minus signs."));
        }
        if !(self.laser_s_max.is_finite() && self.laser_s_max > 0.0 && self.laser_s_max <= 100_000.0) {
            return Err(CamError::new("The laser's full power S value must be more than 0 and at most 100000."));
        }
        Ok(())
    }
}

/// A cutting post: which process it writes for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CuttingDialect {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: CuttingKind,
}

impl CuttingDialect {
    pub fn extension(&self) -> &'static str {
        "nc"
    }
}

/// Every cutting post, in the order people choose from.
pub fn cutting_dialects() -> Vec<CuttingDialect> {
    vec![
        CuttingDialect { id: "plasma_generic", label: "Generic plasma (THC)", kind: CuttingKind::Plasma },
        CuttingDialect { id: "laser_generic", label: "Generic laser", kind: CuttingKind::Laser },
        CuttingDialect { id: "waterjet_generic", label: "Generic waterjet", kind: CuttingKind::Waterjet },
    ]
}

pub fn cutting_dialect(id: &str) -> Option<CuttingDialect> {
    cutting_dialects().into_iter().find(|d| d.id == id)
}

/// One operation of a cutting program: its tool and its cuts as
/// [`super::programmed`] gives them.
#[derive(Clone, Debug, PartialEq)]
pub struct CuttingProgramOp {
    pub name: String,
    pub tool: CuttingTool,
    pub compensation: Compensation,
    /// The head's height between cuts.
    pub clearance: f64,
    pub cuts: Vec<PlannedCut>,
}

/// A cutting program: its operations in order.
#[derive(Clone, Debug, PartialEq)]
pub struct CuttingProgram {
    pub name: String,
    pub comment: String,
    /// 1 to 6: G54 to G59.
    pub work_offset: u8,
    pub operations: Vec<CuttingProgramOp>,
}

/// The lines of a program in `dialect`.
pub fn post_cutting(program: &CuttingProgram, dialect: &CuttingDialect, settings: &CuttingPostSettings) -> Result<String, CamError> {
    settings.validate()?;
    if program.operations.is_empty() {
        return Err(CamError::new("The program has no operations to post."));
    }
    let mill = PostSettings {
        units: settings.units,
        arcs: settings.arcs,
        line_numbers: settings.line_numbers,
        comments: settings.comments,
        ..PostSettings::default()
    };
    let mut out = Output::new(&mill, CommentStyle::Parentheses);
    for line in EXPERIMENTAL_NOTICE {
        out.notice(line);
    }
    if !program.name.trim().is_empty() {
        out.comment(&program.name);
    }
    if !program.comment.trim().is_empty() {
        out.comment(&program.comment);
    }
    for op in &program.operations {
        let t = &op.tool;
        t.validate()?;
        if t.kind != dialect.kind {
            return Err(CamError::new(format!("{}: the {} post cannot run a {} tool.", op.name, dialect.label, t.kind.id())));
        }
        let mut about = format!("T{} {}, kerf {} mm", t.number, t.label(), out.len(t.kerf));
        if let Some(a) = t.amperage.filter(|_| t.kind == CuttingKind::Plasma) {
            about.push_str(&format!(", {} A", out.rpm(a)));
        }
        if !t.consumable.trim().is_empty() {
            about.push_str(&format!(", {}", t.consumable.trim()));
        }
        out.comment(&about);
    }
    let offset = match program.work_offset {
        2 => "G55",
        3 => "G56",
        4 => "G57",
        5 => "G58",
        6 => "G59",
        _ => "G54",
    };
    out.line(format!("G90 G17 {} G40", out.units_code()));
    out.line(offset);
    // Without Z moves every move is at Z0, which is never written.
    let z = |h: f64| if settings.z_moves { h } else { 0.0 };
    if !settings.z_moves {
        // Z known as 0 (never written); X and Y unknown, so the first
        // move writes them.
        out.assume([f64::NAN, f64::NAN, 0.0], 0.0);
    }
    let mut first_move = true;
    for op in &program.operations {
        let t = &op.tool;
        out.comment(&op.name);
        match op.compensation {
            Compensation::Control => {
                out.comment(&format!("Kerf compensation in the control: set D{} to {} (half the kerf).", t.number, out.len(t.kerf / 2.0)))
            }
            Compensation::Wear => out.comment(&format!("Wear compensation: D{} holds only the wear.", t.number)),
            _ => {}
        }
        let (on, off) = match (settings.torch, t.kind) {
            (TorchCodes::M3M5, CuttingKind::Laser) => {
                let s = t.power.unwrap_or(100.0) / 100.0 * settings.laser_s_max;
                (format!("M3 S{}", out.rpm(s)), "M5".to_string())
            }
            (TorchCodes::M3M5, _) => ("M3".to_string(), "M5".to_string()),
            (TorchCodes::M7M8, _) => ("M07".to_string(), "M08".to_string()),
        };
        let thc = settings.thc && t.kind == CuttingKind::Plasma;
        let total = op.cuts.len();
        for (i, c) in op.cuts.iter().enumerate() {
            let what = if c.hole { "hole" } else { "outline" };
            out.comment(&format!("Cut {} of {total}: part {} {what}", i + 1, c.part + 1));
            let pierce: P3 = [c.pierce[0], c.pierce[1], z(t.pierce_height)];
            if settings.z_moves {
                if first_move {
                    out.rapid_z(op.clearance);
                }
                out.rapid([c.pierce[0], c.pierce[1], op.clearance]);
                out.rapid(pierce);
            } else {
                out.rapid(pierce);
            }
            first_move = false;
            out.line(on.clone());
            if t.pierce_time > 0.0 {
                let p = if settings.dwell_milliseconds { out.milliseconds(t.pierce_time) } else { out.seconds(t.pierce_time) };
                out.line(format!("G4 P{p}"));
            }
            let cut = z(t.cut_height);
            out.linear([c.pierce[0], c.pierce[1], cut], c.feed);
            if op.compensation.in_control() {
                out.line(format!("G41 D{}", t.number));
            }
            let arcs = settings.arcs;
            let segment = |out: &mut Output, s: &crate::geom::Segment| -> Result<(), CamError> {
                let to = [s.end[0], s.end[1], cut];
                let m = match s.arc {
                    Some((center, ccw)) if crate::toolpath::cut_as_arc(s.start, s.end, center, ccw) => Move::Arc { to, center, ccw, feed: c.feed },
                    _ => Move::Line { to, feed: c.feed },
                };
                out.motion(&m, arcs, 0.01)
            };
            for s in &c.lead_in {
                segment(&mut out, s)?;
            }
            let height_control = thc && !c.small;
            if height_control {
                out.line(settings.thc_on.trim().to_string());
            }
            for s in c.path.segments() {
                segment(&mut out, &s)?;
            }
            if height_control {
                out.line(settings.thc_off.trim().to_string());
            }
            for s in &c.lead_out {
                segment(&mut out, s)?;
            }
            if op.compensation.in_control() {
                out.line("G40");
            }
            out.line(off.clone());
            if settings.z_moves {
                out.rapid_z(op.clearance);
            }
        }
    }
    out.line("M30");
    Ok(out.finish())
}
