//! PureCAD's Simulate (Manufacture ▸ Actions), as Fusion's: a Simulate card with Display and Info
//! tabs, a playback bar over the view, the tool and its holder moving along the toolpath, and the
//! stock cut away as it goes, coloured by the operation (or tool) that cut it.
//!
//! The engine gives what to play (`cam.simulate`: each operation's moves, the time each ends at,
//! its tool and the stock box). The stock is cut here, for display only, on the CAM crate's height
//! map ([`cam::stock::HeightMap`]): forward play cuts each move once as the tool reaches it; going
//! back starts again from the uncut stock.
// PureCAD: CAM keeps the platform's maths, as crates/cam does (see its lib.rs).
#![allow(clippy::disallowed_methods)]

use egui::{Color32, Pos2, Rect, Stroke, vec2};
use serde_json::Value;
use solidcraft_engine::cam::{self, Move, Tool, stock::Cutter, stock::Grid, stock::HeightMap};

use crate::SolveApp;
use crate::ui_kit::BackingTooltipExt as _;

type P3 = [f64; 3];

/// The playback speed's slider: multiples of the machine's own time.
const SPEEDS: std::ops::RangeInclusive<f64> = 0.05..=500.0;

/// How long a whole program plays at the speed Simulate starts at (seconds), so a long one does
/// not crawl and a short one does not flash by.
const PLAY_SECONDS: f64 = 45.0;

/// How fast the tool is drawn turning (turns a second): its real speed would only flicker.
const SPIN: f64 = 2.5;

/// A chip flying off the cutter: where it is, its velocity and how long it has left (work mm,
/// mm/s, seconds).
#[derive(Clone, Copy, Debug)]
struct Chip {
    at: P3,
    v: P3,
    life: f32,
}

/// One operation as played.
pub struct SimOp {
    pub id: u64,
    pub name: String,
    pub tool: Tool,
    /// The tool's holder: its radius and how far above the tip its bottom is (mm).
    pub holder: Option<(f64, f64)>,
    /// Fabrication: a laser, plasma or waterjet cutter's kerf (mm), its cuts drawn on the sheet.
    pub kerf: Option<f64>,
    /// 3+2 indexed: the operation's own work axes in the world, the tool drawn along its Z. The
    /// stock is not cut by such an operation yet (the height map holds an upright tool's cuts).
    pub axes: Option<[P3; 3]>,
    pub moves: Vec<Move>,
    /// The time each move ends at (seconds from the program's start).
    pub times: Vec<f64>,
    /// Points along the toolpath, in work millimetres, with the time the tool is there and
    /// whether it is a rapid.
    samples: Vec<(P3, f64, bool)>,
}

impl SimOp {
    fn start(&self) -> f64 {
        self.times.first().copied().unwrap_or(0.0)
    }
    fn end(&self) -> f64 {
        self.times.last().copied().unwrap_or(0.0)
    }
}

/// What the Display tab shows.
#[derive(Clone, Copy, Debug)]
pub struct Display {
    pub tool: bool,
    /// 0 the flutes only, 1 with the shaft, 2 with the holder.
    pub tool_part: usize,
    pub tool_clear: bool,
    pub toolpath: bool,
    /// 0 all, 1 behind the tool, 2 ahead of it, 3 the operation's, 4 a tail.
    pub mode: usize,
    pub stock: bool,
    /// 0 material, 1 operation, 2 tool, 3 comparison with the part.
    pub colour: usize,
    pub stock_clear: bool,
    /// The Accuracy level, 0 to 9 (see [`nodes_across`]).
    pub accuracy: usize,
    /// Pause where the tool first collides (a rapid into the stock, or the shaft or holder
    /// meeting it).
    pub stop_on_collision: bool,
    /// The spindle's turn drawn round the tool.
    pub spindle: bool,
}

impl Default for Display {
    fn default() -> Self {
        Display {
            tool: true,
            tool_part: 2,
            tool_clear: false,
            toolpath: true,
            mode: 0,
            stock: true,
            colour: 1,
            stock_clear: false,
            accuracy: 3,
            stop_on_collision: false,
            spindle: false,
        }
    }
}

/// A simulation being played.
pub struct Sim {
    pub setup: u64,
    origin: P3,
    axes: [P3; 3],
    min: P3,
    max: P3,
    pub total: f64,
    pub ops: Vec<SimOp>,
    pub errors: Vec<String>,
    /// The playhead (seconds).
    pub time: f64,
    pub playing: bool,
    /// The playback speed: a multiple of the machine's own time, within [`SPEEDS`].
    pub speed: f64,
    /// The tool's drawn turn (radians) and the chips flying off it while it cuts.
    spin: f64,
    chips: Vec<Chip>,
    /// A simple random sequence for the chips.
    seed: u64,
    pub display: Display,
    /// 0 Display, 1 Info.
    pub tab: usize,
    map: HeightMap,
    /// Heights as last coloured, and which operation (1-based; 0 uncut) cut each node.
    seen: Vec<f64>,
    by: Vec<u16>,
    /// The next move not cut yet: operation and move.
    cursor: (usize, usize),
    /// The accuracy the map was made for.
    made_for: usize,
    /// Collisions found so far: when, and what.
    pub collisions: Vec<(f64, String)>,
    /// The moves already reported, so each collides once.
    reported: std::collections::BTreeSet<(usize, usize)>,
    /// The part's top over each node, for Comparison (made when first asked for, for the map's
    /// accuracy).
    part: Option<(usize, HeightMap)>,
    /// The bodies the setup machines, by name (none: every shown body), and those that are not
    /// the part (its stock body and fixtures).
    bodies: Vec<String>,
    not_part: Vec<String>,
    /// The stock body's surface in work coordinates, when the stock is a solid (Fusion's From
    /// Solid): the simulation starts from its shape, not its box.
    stock_mesh: Option<cam::collision::TriMesh>,
    stats: Vec<OpStats>,
}

/// What an operation does, for the Statistics tab.
#[derive(Clone, Debug, Default)]
pub struct OpStats {
    pub name: String,
    pub tool: u32,
    pub moves: usize,
    pub cut_seconds: f64,
    pub rapid_seconds: f64,
    pub cut_length: f64,
    pub rapid_length: f64,
}

impl Sim {
    /// Reads `cam.simulate`'s reply.
    pub fn from_reply(reply: &Value) -> Option<Sim> {
        let v3 = |v: &Value| -> Option<P3> { serde_json::from_value(v.clone()).ok() };
        let mut ops = Vec::new();
        let mut errors = Vec::new();
        for op in reply["operations"].as_array()? {
            if op["ok"].as_bool() != Some(true) {
                errors.push(format!("{}: {}", op["name"].as_str().unwrap_or_default(), op["error"].as_str().unwrap_or_default()));
                continue;
            }
            let (Ok(tool), Ok(moves), Ok(times)) = (
                serde_json::from_value::<Tool>(op["tool"].clone()),
                serde_json::from_value::<Vec<Move>>(op["moves"].clone()),
                serde_json::from_value::<Vec<f64>>(op["times"].clone()),
            ) else {
                continue;
            };
            if moves.is_empty() || moves.len() != times.len() {
                continue;
            }
            let samples = samples(&moves, &times);
            ops.push(SimOp {
                id: op["id"].as_u64().unwrap_or_default(),
                name: op["name"].as_str().unwrap_or_default().to_string(),
                tool,
                holder: op["holder"]["diameter"].as_f64().zip(op["holder"]["stick_out"].as_f64()).map(|(d, s)| (d / 2.0, s)),
                kerf: op["kerf"].as_f64().filter(|k| k.is_finite() && *k > 0.0),
                axes: serde_json::from_value::<[P3; 3]>(op["axes"].clone()).ok().filter(|a| a.iter().flatten().all(|v| v.is_finite())),
                moves,
                times,
                samples,
            });
        }
        let stats = ops.iter().map(op_stats).collect();
        let min = v3(&reply["stock"]["min"])?;
        let max = v3(&reply["stock"]["max"])?;
        let display = Display::default();
        let map = stock_map(min, max, nodes_across(display.accuracy));
        let nodes = map.z.len();
        Some(Sim {
            setup: reply["setup"].as_u64()?,
            origin: v3(&reply["origin"])?,
            axes: serde_json::from_value(reply["axes"].clone()).ok()?,
            min,
            max,
            total: reply["seconds"].as_f64().unwrap_or_default(),
            ops,
            errors,
            time: 0.0,
            playing: false,
            speed: shown_speed((reply["seconds"].as_f64().unwrap_or_default() / PLAY_SECONDS).clamp(*SPEEDS.start(), *SPEEDS.end())),
            spin: 0.0,
            chips: Vec::new(),
            seed: 0x9e37_79b9_7f4a_7c15,
            display,
            tab: 0,
            seen: map.z.clone(),
            map,
            by: vec![0; nodes],
            cursor: (0, 0),
            made_for: display.accuracy,
            collisions: Vec::new(),
            reported: std::collections::BTreeSet::new(),
            part: None,
            bodies: Vec::new(),
            not_part: Vec::new(),
            stock_mesh: None,
            stats,
        })
    }

    /// The bodies the part is made of, from the setup (Comparison).
    pub fn with_bodies(mut self, bodies: Vec<String>, not_part: Vec<String>) -> Sim {
        self.bodies = bodies;
        self.not_part = not_part;
        self
    }

    /// The axes the tool of operation `oi` is drawn in: its own (a tool orientation), else the
    /// setup's.
    fn tool_axes(&self, oi: usize) -> [P3; 3] {
        self.ops.get(oi).and_then(|op| op.axes).unwrap_or(self.axes)
    }

    /// A point in work coordinates, in the model.
    fn world(&self, w: P3) -> P3 {
        std::array::from_fn(|k| self.origin[k] + w[0] * self.axes[0][k] + w[1] * self.axes[1][k] + w[2] * self.axes[2][k])
    }

    /// The operation and move the playhead is in, and where the tool's tip is (work mm).
    pub fn at(&self, t: f64) -> Option<(usize, usize, P3)> {
        let oi = self.ops.iter().position(|op| op.end() >= t).unwrap_or(self.ops.len().checked_sub(1)?);
        let op = self.ops.get(oi)?;
        let mi = op.times.partition_point(|&e| e < t).min(op.moves.len() - 1);
        let to = op.moves[mi].to();
        if mi == 0 {
            return Some((oi, 0, to));
        }
        let from = op.moves[mi - 1].to();
        let (t0, t1) = (op.times[mi - 1], op.times[mi]);
        let f = if t1 > t0 { ((t - t0) / (t1 - t0)).clamp(0.0, 1.0) } else { 1.0 };
        Some((oi, mi, along(from, &op.moves[mi], f)))
    }

    /// Cuts the stock up to the playhead: whole moves once, and the move the tool is in as far as
    /// it has gone. Going back starts again from the uncut stock.
    fn cut_to_playhead(&mut self) {
        if self.made_for != self.display.accuracy {
            self.reset();
        }
        let Some((oi, mi, tip)) = self.at(self.time) else { return };
        if (oi, mi) < self.cursor {
            self.reset();
        }
        // Whole moves before the one the tool is in.
        while self.cursor < (oi, mi) {
            let (o, m) = self.cursor;
            let Some(op) = self.ops.get(o) else { break };
            if m < op.moves.len() {
                if m > 0 {
                    let from = op.moves[m - 1].to();
                    let mv = op.moves[m];
                    let when = op.times.get(m).copied().unwrap_or(self.time);
                    self.cut(o, from, &mv, Some((m, when)));
                }
                self.cursor = (o, m + 1);
            } else {
                self.cursor = (o + 1, 0);
            }
        }
        // The move the tool is in, as far as the tip.
        if mi > 0
            && let Some(op) = self.ops.get(oi)
        {
            let from = op.moves[mi - 1].to();
            let partial = match op.moves[mi] {
                Move::Arc { .. } => {
                    let points = cam::toolpath::move_points(from, &op.moves[mi], 0.05);
                    let f = self.fraction(oi, mi);
                    let n = ((points.len() as f64) * f).floor() as usize;
                    let mut last = from;
                    let mut lines = Vec::new();
                    for p in points.into_iter().take(n) {
                        lines.push((last, p));
                        last = p;
                    }
                    lines.push((last, tip));
                    lines
                }
                _ => vec![(from, tip)],
            };
            // A rapid stays a rapid as far as the tip, so one into the stock is found while the
            // tool is still in it, and at the end of the program, where the last move is never whole.
            let rapid = matches!(op.moves[mi], Move::Rapid { .. });
            let feed = 1.0;
            let when = self.time;
            for (a, b) in partial {
                let piece = if rapid { Move::Rapid { to: b } } else { Move::Line { to: b, feed } };
                self.cut(oi, a, &piece, Some((mi, when)));
            }
        }
    }

    fn fraction(&self, oi: usize, mi: usize) -> f64 {
        let op = &self.ops[oi];
        let (t0, t1) = (op.times[mi.saturating_sub(1)], op.times[mi]);
        if t1 > t0 { ((self.time - t0) / (t1 - t0)).clamp(0.0, 1.0) } else { 1.0 }
    }

    /// Cuts one move and colours the nodes it lowered with its operation; a rapid that takes
    /// material off, or a shaft or holder that meets the stock, is a collision (`at`: the move
    /// and the time to report it at).
    fn cut(&mut self, oi: usize, from: P3, m: &Move, at: Option<(usize, f64)>) {
        let Some(op) = self.ops.get(oi) else { return };
        // A tilted tool: not cut into the height map, which holds an upright tool's cuts.
        if op.axes.is_some() {
            return;
        }
        // A wall the tool only runs alongside (a contour round the part) is not shaved by the
        // toolpath's rounding: as Fusion's, the part's walls stay the stock's.
        let cutter = Cutter::of(&op.tool).with_slack(SIDE_SLACK);
        let (radius, flutes) = (op.tool.diameter / 2.0 - SIDE_SLACK, op.tool.flute_length);
        let name = op.name.clone();
        // Above the flutes, the shaft and holder take nothing off: stock there before the move
        // is a hit.
        let tip = m.to();
        let shaft = at.is_some() && self.highest_within(tip, radius) > tip[2] + flutes + 1e-3;
        // The holder, wider than the tool, from its stick-out up: stock there before the move is
        // a hit.
        let holder = at.is_some() && op.holder.is_some_and(|(hr, reach)| self.highest_within(tip, hr - SIDE_SLACK) > tip[2] + reach + 1e-3);
        let removals = self.map.cut_move(&cutter, from, m);
        if let Some((mi, when)) = at
            && !self.reported.contains(&(oi, mi))
        {
            let rapid = matches!(m, Move::Rapid { .. }) && removals.iter().any(|r| r.cut(cam::stock::RAPID_TOLERANCE));
            if rapid || shaft || holder {
                let what = if rapid {
                    "a rapid move goes into the stock"
                } else if holder {
                    "the tool's holder meets the stock"
                } else {
                    "the shaft or holder meets the stock"
                };
                self.reported.insert((oi, mi));
                self.collisions.push((when, format!("{name}: {}", solidcraft_ui_text::tr_label(what))));
            }
        }
        let mark = u16::try_from(oi + 1).unwrap_or(u16::MAX);
        for r in removals {
            let Some([i0, i1, j0, j1]) = r.nodes else { continue };
            for j in j0..=j1.min(self.map.grid.ny.saturating_sub(1)) {
                for i in i0..=i1.min(self.map.grid.nx.saturating_sub(1)) {
                    let k = self.map.grid.index(i, j);
                    if let (Some(z), Some(seen)) = (self.map.z.get(k), self.seen.get_mut(k))
                        && *z < *seen - 1e-6
                    {
                        *seen = *z;
                        if let Some(b) = self.by.get_mut(k) {
                            *b = mark;
                        }
                    }
                }
            }
        }
    }

    /// The tool's turn and the chips: while playing and cutting, the tool turns and throws chips
    /// out and up from its edge; they fall and fade.
    fn animate(&mut self, dt: f64) {
        for c in &mut self.chips {
            c.v[2] -= 9_810.0 * 0.02 * dt;
            for k in 0..3 {
                c.at[k] += c.v[k] * dt;
            }
            c.life -= dt as f32;
        }
        self.chips.retain(|c| c.life > 0.0);
        if !self.playing {
            return;
        }
        self.spin = (self.spin + dt * SPIN * std::f64::consts::TAU) % std::f64::consts::TAU;
        let Some((oi, mi, tip)) = self.at(self.time) else { return };
        let Some(op) = self.ops.get(oi) else { return };
        let r = (op.tool.diameter / 2.0).max(0.1);
        // Cutting: a feed move with material at the tip's height round the tool.
        let feeding = op.moves.get(mi).is_some_and(|m| !matches!(m, Move::Rapid { .. }));
        if !feeding || self.highest_within(tip, r * 1.05) < tip[2] + 1e-3 || self.chips.len() > 300 {
            return;
        }
        let count = (dt * 60.0).ceil().clamp(1.0, 6.0) as usize;
        for _ in 0..count {
            self.seed = self.seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let a = (self.seed >> 11) as f64 / (1u64 << 53) as f64;
            let b = ((self.seed >> 3) & 0xff) as f64 / 255.0;
            let angle = self.spin + a * std::f64::consts::TAU;
            let (c, s) = (angle.cos(), angle.sin());
            let speed = r * (8.0 + 10.0 * b);
            self.chips.push(Chip {
                at: [tip[0] + r * c, tip[1] + r * s, tip[2] + r * 0.3],
                // Out along the cutting edge's turn (clockwise from above) and up.
                v: [speed * (c + s * 0.8), speed * (s - c * 0.8), speed * (1.2 + b)],
                life: 0.5 + 0.4 * b as f32,
            });
        }
    }

    fn reset(&mut self) {
        let block = stock_map(self.min, self.max, nodes_across(self.display.accuracy));
        // A stock that is a solid starts as its shape: where it has no material (a frame's
        // hole) the nodes stand at the bottom, with nothing to cut.
        self.map = match &self.stock_mesh {
            Some(mesh) => HeightMap::top_of_mesh(block.grid, block.bottom, mesh),
            None => block,
        };
        self.seen = self.map.z.clone();
        self.by = vec![0; self.map.z.len()];
        self.cursor = (0, 0);
        self.made_for = self.display.accuracy;
        self.collisions.clear();
        self.reported.clear();
    }

    /// The highest stock within `radius` of a point (work X and Y).
    fn highest_within(&self, p: P3, radius: f64) -> f64 {
        let g = self.map.grid;
        let (Some((i0, i1)), Some((j0, j1))) = (g.span(0, p[0] - radius, p[0] + radius), g.span(1, p[1] - radius, p[1] + radius)) else {
            return self.map.bottom;
        };
        let mut top = self.map.bottom;
        for j in j0..=j1 {
            for i in i0..=i1 {
                if cam::plane::length(g.x(i) - p[0], g.y(j) - p[1]) <= radius {
                    top = top.max(self.map.at(i, j));
                }
            }
        }
        top
    }

    /// The volume taken off so far (mm³).
    pub fn removed(&self) -> f64 {
        let area = self.map.grid.cell_area();
        self.map.z.iter().map(|z| (self.max[2] - z).max(0.0) * area).sum()
    }

    /// The start of the operation before the playhead's (or this one's, when well into it).
    fn previous_op(&self) -> f64 {
        let Some((oi, _, _)) = self.at(self.time) else { return 0.0 };
        let start = self.ops[oi].start();
        if self.time - start > 0.5 || oi == 0 { start } else { self.ops[oi - 1].start() }
    }

    fn next_op(&self) -> f64 {
        let Some((oi, _, _)) = self.at(self.time) else { return self.total };
        self.ops.get(oi + 1).map_or(self.total, SimOp::start)
    }

    /// One move back or on.
    fn step(&self, forward: bool) -> f64 {
        let times: Vec<f64> = self.ops.iter().flat_map(|op| op.times.iter().copied()).collect();
        if forward {
            times.into_iter().find(|&e| e > self.time + 1e-9).unwrap_or(self.total)
        } else {
            times.into_iter().rev().find(|&e| e < self.time - 1e-9).unwrap_or(0.0)
        }
    }
}

/// A point a fraction `f` along a move from `from`.
fn along(from: P3, m: &Move, f: f64) -> P3 {
    match m {
        Move::Arc { .. } => {
            let points = cam::toolpath::move_points(from, m, 0.05);
            if points.is_empty() {
                return m.to();
            }
            let x = f * points.len() as f64;
            let k = x.floor() as usize;
            let a = if k == 0 { from } else { points[(k - 1).min(points.len() - 1)] };
            let b = points[k.min(points.len() - 1)];
            let g = x - k as f64;
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * g)
        }
        _ => {
            let to = m.to();
            std::array::from_fn(|i| from[i] + (to[i] - from[i]) * f)
        }
    }
}

/// Points along the moves with their times, for drawing the toolpath.
fn samples(moves: &[Move], times: &[f64]) -> Vec<(P3, f64, bool)> {
    let mut out = Vec::new();
    let mut at = moves[0].to();
    out.push((at, times[0], true));
    for (k, m) in moves.iter().enumerate().skip(1) {
        let (t0, t1) = (times[k - 1], times[k]);
        let rapid = matches!(m, Move::Rapid { .. });
        let points = match m {
            Move::Arc { .. } => cam::toolpath::move_points(at, m, 0.05),
            _ => vec![m.to()],
        };
        let n = points.len().max(1) as f64;
        for (i, p) in points.into_iter().enumerate() {
            out.push((p, t0 + (t1 - t0) * (i + 1) as f64 / n, rapid));
        }
        at = m.to();
    }
    out
}

/// How far inside the tool's side a stock node must be for Simulate to cut it, or for the shaft
/// or holder to meet it (mm): a toolpath's rounding, not the material.
const SIDE_SLACK: f64 = 0.02;

/// The uncut stock on a grid `across` nodes along its longer side.
/// The stock grid's nodes across its longest side for an Accuracy level (0 to 9, snapping, as
/// Fusion's): 3, the default, gives 120.
fn nodes_across(level: usize) -> usize {
    60 + 20 * level.min(9)
}

fn stock_map(min: P3, max: P3, across: usize) -> HeightMap {
    let longest = (max[0] - min[0]).max(max[1] - min[1]).max(1e-3);
    let across = across.clamp(20, 300) as f64;
    let grid = Grid::for_stock([min[0], min[1]], [max[0], max[1]], longest / across, (across * across) as usize);
    HeightMap::flat(grid, min[2], max[2])
}

/// Starts Simulate for a setup (none: the last one).
/// Simulates `setup`'s operations, or only `operation` when one is given (an operation's
/// right-click), as Fusion's.
pub fn start(app: &mut SolveApp, setup: Option<u64>, operation: Option<u64>) {
    let mut params = serde_json::Map::new();
    if let Some(id) = setup {
        params.insert("setup".into(), id.into());
    }
    if let Some(id) = operation {
        params.insert("operation".into(), id.into());
    }
    let params = serde_json::Value::Object(params);
    match app.run("cam.simulate", params) {
        Ok(reply) => match Sim::from_reply(&reply) {
            Some(sim) if !sim.ops.is_empty() => {
                if let Some(why) = sim.errors.first() {
                    app.set_status(why.clone(), true);
                }
                let (bodies, not_part) = app.session.doc.cam.setup(sim.setup).map_or_else(Default::default, |s| {
                    let mut not_part = s.fixtures.clone();
                    if !s.stock.body.is_empty() {
                        not_part.push(s.stock.body.clone());
                    }
                    (s.bodies.clone(), not_part)
                });
                let mut sim = sim.with_bodies(bodies, not_part);
                let solid = app.session.doc.cam.setup(sim.setup).and_then(|s| {
                    (s.stock.mode == solidcraft_engine::doc::cam::StockMode::FromSolid && !s.stock.body.is_empty()).then(|| s.stock.body.clone())
                });
                if let Some(name) = solid {
                    let mesh = work_mesh(app, &sim, |n| n == name);
                    sim.stock_mesh = (!mesh.triangles.is_empty()).then_some(mesh);
                    sim.reset();
                }
                app.manufacture.sim = Some(sim);
            }
            Some(sim) => app.set_status(sim.errors.first().cloned().unwrap_or_else(|| app.tr_label("Nothing to simulate").to_string()), true),
            None => app.set_status(app.tr_label("Nothing to simulate").to_string(), true),
        },
        Err(why) => app.set_status(why, true),
    }
}

/// The Simulate card and the playback bar, each frame while a simulation is open; the playhead
/// moves on while playing, and the stock is cut up to it.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut sim) = app.manufacture.sim.take() else { return };
    if !crate::manufacture_workspace::active(app) {
        return;
    }
    // Playing: the machine's time at the chosen speed.
    let dt = ctx.input(|i| f64::from(i.stable_dt)).min(0.1);
    if sim.playing {
        sim.time = (sim.time + dt * sim.speed.clamp(*SPEEDS.start(), *SPEEDS.end())).min(sim.total);
        if sim.time >= sim.total {
            sim.playing = false;
        }
        ctx.request_repaint();
    }
    sim.animate(dt);
    if !sim.chips.is_empty() {
        ctx.request_repaint();
    }
    let keep = card(app, ctx, &mut sim);
    if let Some(rect) = app.viewport.rect {
        playback_bar(app, ctx, &mut sim, rect);
    }
    let found = sim.collisions.len();
    sim.cut_to_playhead();
    // Stop on collision: the playhead goes back to the first new one and waits.
    if sim.display.stop_on_collision
        && sim.playing
        && let Some((when, what)) = sim.collisions.get(found).cloned()
    {
        sim.playing = false;
        sim.time = when;
        app.set_status(what, true);
    }
    if sim.display.colour == 3 && sim.part.as_ref().is_none_or(|(made, _)| *made != sim.display.accuracy) {
        let part = part_map(app, &sim);
        sim.part = Some((sim.display.accuracy, part));
    }
    if keep {
        app.manufacture.sim = Some(sim);
    }
}

/// The Simulate card: Display and Info tabs, and Exit Simulation. Whether it stays open.
fn card(app: &SolveApp, ctx: &egui::Context, sim: &mut Sim) -> bool {
    let t = solidcraft_theme::Tokens::get();
    let at =
        app.viewport.rect.map_or(egui::pos2(t.space_24 * 40.0, t.space_24 * 4.0), |r| egui::pos2(r.right() - t.space_12, r.top() + t.space_24 * 3.0));
    let title = app.tr_label("Simulate").to_uppercase();
    let (closed, action) = crate::ui_kit::Window::new(egui::Id::unique("sc_cam_simulate"), "cam_simulate", &title)
        .placed(egui::Align2::RIGHT_TOP, at)
        .fields()
        .actions("", app.tr_label("Exit Simulation"), None)
        .show(ctx, true, |ui| {
            let tabs = [app.tr_label("Display"), app.tr_label("Info"), app.tr_label("Statistics")];
            let config = crate::ui_kit::Segments { page_switch: true, compact: true, ..Default::default() };
            crate::ui_kit::segmented(ui, &mut sim.tab, &tabs, config);
            match sim.tab {
                0 => display_tab(app, ui, sim),
                1 => info_tab(app, ui, sim),
                _ => statistics_tab(app, ui, sim),
            }
        });
    !(closed || action == crate::ui_kit::Action::Cancel)
}

fn display_tab(app: &SolveApp, ui: &mut egui::Ui, sim: &mut Sim) {
    let d = &mut sim.display;
    let check = |ui: &mut egui::Ui, label: &str, on: &mut bool| {
        crate::ui_kit::row(ui, app.tr_label(label), |ui| ui.checkbox(on, ""));
    };
    crate::ui_kit::section(ui, "cam_sim_tool", "Tool", true, |ui| {
        check(ui, "Show tool", &mut d.tool);
        let parts = [app.tr_label("Flute"), app.tr_label("Shaft"), app.tr_label("Holder")];
        crate::ui_kit::choice_row(ui, "Tool", "cam_sim_tool_part", &mut d.tool_part, &parts);
        check(ui, "Transparent", &mut d.tool_clear);
    });
    crate::ui_kit::section(ui, "cam_sim_toolpath", "Toolpath", true, |ui| {
        check(ui, "Show toolpath", &mut d.toolpath);
        let modes = [app.tr_label("All toolpaths"), app.tr_label("Behind"), app.tr_label("Ahead"), app.tr_label("Operation"), app.tr_label("Tail")];
        crate::ui_kit::choice_row(ui, "Mode", "cam_sim_mode", &mut d.mode, &modes);
    });
    crate::ui_kit::section(ui, "cam_sim_stock", "Stock", true, |ui| {
        check(ui, "Show stock", &mut d.stock);
        let colours = [app.tr_label("Material"), app.tr_label("Operation"), app.tr_label("Tool"), app.tr_label("Comparison")];
        crate::ui_kit::choice_row(ui, "Colour by", "cam_sim_colour", &mut d.colour, &colours);
        crate::ui_kit::row(ui, app.tr_label("Accuracy"), |ui| {
            crate::ui_kit::slider(
                ui,
                &mut d.accuracy,
                0..=9,
                crate::ui_kit::Slider { integer: true, step: Some(1.0), format: |v| format!("{v:.0}"), ..Default::default() },
            )
        });
        check(ui, "Transparent", &mut d.stock_clear);
        check(ui, "Stop on collision", &mut d.stop_on_collision);
    });
    crate::ui_kit::section(ui, "cam_sim_view", "View", true, |ui| {
        check(ui, "Show spindle direction", &mut d.spindle);
    });
    crate::ui_kit::section(ui, "cam_sim_playback", "Playback", true, |ui| {
        // A slider, logarithmic so the slow end has room: from a twentieth of the machine's
        // speed, to watch a cut closely, to 500×.
        crate::ui_kit::row(ui, app.tr_label("Speed"), |ui| {
            let config = crate::ui_kit::Slider {
                logarithmic: true,
                format: |v| if v < 1.0 { format!("{v:.2}×") } else { format!("{v:.0}×") },
                ..Default::default()
            };
            crate::ui_kit::slider(ui, &mut sim.speed, SPEEDS, config)
        });
    });
}

fn info_tab(app: &SolveApp, ui: &mut egui::Ui, sim: &Sim) {
    let line = |ui: &mut egui::Ui, label: &str, value: String| {
        crate::ui_kit::row(ui, app.tr_label(label), |ui| ui.label(value));
    };
    let len = |v: f64| crate::dialogs_tool_library::shown_len(app, v);
    let clock = crate::manufacture_workspace::clock;
    match sim.at(sim.time) {
        Some((oi, mi, tip)) => {
            let op = &sim.ops[oi];
            line(ui, "Operation", op.name.clone());
            line(ui, "Tool", format!("T{} {} (Ø{})", op.tool.number, op.tool.name, len(op.tool.diameter)));
            let (kind, feed) = match op.moves[mi] {
                Move::Rapid { .. } => (app.tr_label("Rapid").to_string(), String::new()),
                Move::Line { feed, .. } | Move::Arc { feed, .. } => {
                    (app.tr_label("Feed").to_string(), crate::dialogs_tool_library::shown_feed(app, feed))
                }
            };
            line(ui, "Move", if feed.is_empty() { kind } else { format!("{kind} {feed}") });
            line(ui, "X", len(tip[0]));
            line(ui, "Y", len(tip[1]));
            line(ui, "Z", len(tip[2]));
        }
        None => line(ui, "Operation", String::new()),
    }
    line(ui, "Time", format!("{} / {}", clock(sim.time), clock(sim.total)));
    let done = if sim.total > 0.0 { sim.time / sim.total * 100.0 } else { 0.0 };
    line(ui, "Progress", format!("{done:.0}%"));
    line(ui, "Collisions", sim.collisions.len().to_string());
    for why in &sim.errors {
        crate::ui_kit::text(ui, why, crate::ui_kit::Text::Hint("cam_sim_error"));
    }
}

/// The Statistics tab: each operation's moves, times and lengths, the program's totals, the
/// material taken off so far and the collisions found.
fn statistics_tab(app: &SolveApp, ui: &mut egui::Ui, sim: &Sim) {
    let line = |ui: &mut egui::Ui, label: &str, value: String| {
        crate::ui_kit::row(ui, app.tr_label(label), |ui| ui.label(value));
    };
    let len = |v: f64| crate::dialogs_tool_library::shown_len(app, v);
    let clock = crate::manufacture_workspace::clock;
    let (k, unit) = crate::prefs::unit_scale(&app.session.doc.units);
    let volume = |mm3: f64| format!("{:.2} {unit}³", mm3 * k.powi(3));
    let total = sim.stats.iter().fold(OpStats::default(), |a, s| OpStats {
        moves: a.moves + s.moves,
        cut_seconds: a.cut_seconds + s.cut_seconds,
        rapid_seconds: a.rapid_seconds + s.rapid_seconds,
        cut_length: a.cut_length + s.cut_length,
        rapid_length: a.rapid_length + s.rapid_length,
        ..a
    });
    let changes = sim.stats.windows(2).filter(|w| w[0].tool != w[1].tool).count();
    crate::ui_kit::section(ui, "cam_sim_totals", "Program", true, |ui| {
        line(ui, "Machining time", clock(total.cut_seconds + total.rapid_seconds));
        line(ui, "Cutting time", clock(total.cut_seconds));
        line(ui, "Rapid time", clock(total.rapid_seconds));
        line(ui, "Cutting distance", len(total.cut_length));
        line(ui, "Rapid distance", len(total.rapid_length));
        line(ui, "Moves", total.moves.to_string());
        line(ui, "Operations", sim.stats.len().to_string());
        line(ui, "Tool changes", changes.to_string());
        line(ui, "Material removed", volume(sim.removed()));
        line(ui, "Collisions", sim.collisions.len().to_string());
    });
    if let Some((_, part)) = sim.part.as_ref().filter(|(made, _)| *made == sim.display.accuracy) {
        let left = cam::stock::remaining(&sim.map, part, 0.01, 1.0);
        crate::ui_kit::section(ui, "cam_sim_left", "Comparison", true, |ui| {
            line(ui, "Most stock left", len(left.max));
            line(ui, "Stock left beside the part", len(left.beside));
            line(ui, "Deepest gouge", len(left.gouge));
        });
    }
    for (i, s) in sim.stats.iter().enumerate() {
        crate::ui_kit::section(ui, format!("cam_sim_op_{i}"), &s.name, false, |ui| {
            line(ui, "Tool", format!("T{}", s.tool));
            line(ui, "Machining time", clock(s.cut_seconds + s.rapid_seconds));
            line(ui, "Cutting distance", len(s.cut_length));
            line(ui, "Rapid distance", len(s.rapid_length));
            line(ui, "Moves", s.moves.to_string());
        });
    }
    for (when, what) in &sim.collisions {
        crate::ui_kit::text(ui, &format!("{} {what}", clock(*when)), crate::ui_kit::Text::Hint("cam_sim_collision"));
    }
}

/// An operation's moves, times and lengths.
fn op_stats(op: &SimOp) -> OpStats {
    let mut s = OpStats { name: op.name.clone(), tool: op.tool.number, moves: op.moves.len(), ..OpStats::default() };
    for k in 1..op.moves.len() {
        let length = cam::toolpath::move_length(op.moves[k - 1].to(), &op.moves[k]);
        let seconds = op.times[k] - op.times[k - 1];
        if matches!(op.moves[k], Move::Rapid { .. }) {
            s.rapid_seconds += seconds;
            s.rapid_length += length;
        } else {
            s.cut_seconds += seconds;
            s.cut_length += length;
        }
    }
    s
}

/// The part's top over each node of the stock's grid, from the display meshes of the bodies the
/// setup machines (display only: Comparison colouring).
fn part_map(app: &SolveApp, sim: &Sim) -> HeightMap {
    let mesh = work_mesh(app, sim, |name| {
        let part = if sim.bodies.is_empty() { app.session.body_visible(name) } else { sim.bodies.iter().any(|b| b == name) };
        part && !sim.not_part.iter().any(|b| b == name)
    });
    HeightMap::top_of_mesh(sim.map.grid, sim.map.bottom, &mesh)
}

/// The display meshes of the bodies `keep` takes, by name, in the setup's work coordinates.
fn work_mesh(app: &SolveApp, sim: &Sim, keep: impl Fn(&str) -> bool) -> cam::collision::TriMesh {
    let st = crate::open_meshing::shown_world(app);
    let mut mesh = cam::collision::TriMesh { vertices: Vec::new(), triangles: Vec::new() };
    let to_work = |p: [f64; 3]| -> P3 {
        let d = [p[0] - sim.origin[0], p[1] - sim.origin[1], p[2] - sim.origin[2]];
        std::array::from_fn(|k| d[0] * sim.axes[k][0] + d[1] * sim.axes[k][1] + d[2] * sim.axes[k][2])
    };
    for body in &st.bodies {
        let name = body.name.to_string();
        if !keep(&name) {
            continue;
        }
        // Handed to the CAM crate whole: it reads the triangles (`HeightMap::top_of_mesh`).
        let m = body.mesh();
        let solidcraft_engine::geom::Mesh { positions, triangles: corners, .. } = &*m;
        mesh.append(positions.iter().map(|p| to_work([p.x, p.y, p.z])), corners);
    }
    mesh
}

/// Fusion's playback bar over the view: to the start, the operation before, a move back,
/// play or pause, a move on, the next operation, to the end; and the playhead's slider.
fn playback_bar(app: &SolveApp, ctx: &egui::Context, sim: &mut Sim, view: Rect) {
    let t = solidcraft_theme::Tokens::get();
    let button = t.space_24;
    let width = button * 7.0 + t.space_4 * 6.0 + t.space_12 * 2.0;
    let height = button * 2.0 + t.space_12 * 2.0;
    let rect = Rect::from_center_size(
        egui::pos2(view.center().x, view.bottom() - t.space_24 * 3.0 - height / 2.0),
        vec2(width.max(t.space_24 * 12.0), height),
    );
    let container = crate::ui_kit::Container::new(ctx, crate::ui_kit::Surface::Navigation);
    let frame = container.frame(ctx, t.overlay, crate::frame::Side::Right);
    container.area(egui::Id::unique("sc_cam_sim_bar")).order(egui::Order::Middle).fixed_pos(rect.min).fade_in(false).show(ctx, |ui| {
        let (outer, _) = ui.allocate_exact_size(rect.size(), egui::Sense::hover());
        crate::ui_kit::Container::paint_frame(ui.painter(), frame, outer.shrink(frame.stroke.width));
        let row_left = outer.center().x - (button * 7.0 + t.space_4 * 6.0) / 2.0;
        let controls: [(&[&str], &str); 7] = [
            (&["first"], "Back to the start"),
            (&["back", "back"], "The operation before"),
            (&["back"], "One move back"),
            (if sim.playing { &["pause"] } else { &["play"] }, if sim.playing { "Pause" } else { "Play" }),
            (&["forward"], "One move on"),
            (&["forward", "forward"], "The next operation"),
            (&["last"], "To the end"),
        ];
        for (k, (glyphs, tip)) in controls.into_iter().enumerate() {
            let at = Rect::from_min_size(egui::pos2(row_left + k as f32 * (button + t.space_4), outer.top() + t.space_12), vec2(button, button));
            let response = ui.interact(at, ui.scope_id().with(("sim_button", k)), egui::Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(at, t.radius_sm, t.hover);
            }
            let spread = if glyphs.len() > 1 { t.space_4 } else { 0.0 };
            for (g, glyph) in glyphs.iter().enumerate() {
                let dx = (g as f32 - (glyphs.len() as f32 - 1.0) / 2.0) * spread * 1.5;
                crate::ui_kit::icons::glyphs::transport_glyph(ui.painter(), at.center() + vec2(dx, 0.0), glyph, t.icon);
            }
            let label = app.tr_label(tip);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            if response.backing_on_hover_text(label).clicked() {
                match k {
                    0 => (sim.time, sim.playing) = (0.0, false),
                    1 => sim.time = sim.previous_op(),
                    2 => (sim.time, sim.playing) = (sim.step(false), false),
                    3 => {
                        if sim.time >= sim.total {
                            sim.time = 0.0;
                        }
                        sim.playing = !sim.playing;
                    }
                    4 => (sim.time, sim.playing) = (sim.step(true), false),
                    5 => sim.time = sim.next_op(),
                    _ => (sim.time, sim.playing) = (sim.total, false),
                }
            }
        }
        let slider = Rect::from_min_max(
            egui::pos2(outer.left() + t.space_12, outer.top() + t.space_12 * 1.5 + button),
            egui::pos2(outer.right() - t.space_12, outer.bottom() - t.space_4),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(slider), |ui| {
            ui.spacing_mut().slider_width = slider.width() - t.space_12;
            let mut at = sim.time;
            let total = sim.total.max(1e-6);
            if crate::ui_kit::slider(ui, &mut at, 0.0..=total, crate::ui_kit::Slider { show_value: false, ..Default::default() }).changed() {
                sim.time = at;
                sim.playing = false;
            }
        });
    });
}

/// The simulation in the view: the stock as cut, the toolpath as the mode shows it, and the tool.
pub fn paint(app: &SolveApp, painter: &egui::Painter, proj: &crate::viewport::Proj) {
    let Some(sim) = app.manufacture.sim.as_ref() else { return };
    let t = solidcraft_theme::Tokens::get();
    let tool = sim.display.tool.then(|| sim.at(sim.time)).flatten();
    // The stock behind the tool, the tool, then the stock in front of it: the tool used to be
    // drawn over everything, showing through the material it was cutting behind.
    // The tool as a segment up its axis (tip to holder top, world): each stock column is in
    // front of it when nearer than the tool's own point at that column's height. One depth (the
    // tip's) drew the stock behind the holder over it, so the tool was cut off or vanished as
    // the view turned.
    let split = tool.map(|(oi, _, tip)| {
        let op = &sim.ops[oi];
        let r = (op.tool.diameter / 2.0).max(0.1);
        let reach = op.tool.length.max(op.tool.flute_length.max(r)) + r * 6.0;
        (sim.world(tip), sim.tool_axes(oi)[2], reach)
    });
    let [far, near] = if sim.display.stock { paint_stock(sim, proj, &t, split) } else { Default::default() };
    painter.add(egui::Shape::mesh(far));
    if let Some((oi, _, tip)) = tool {
        paint_tool(sim, &sim.ops[oi].tool, sim.tool_axes(oi), tip, painter, proj, &t);
    }
    painter.add(egui::Shape::mesh(near));
    paint_chips(sim, painter, proj, &t);
    paint_kerf(sim, painter, proj, &t);
    if sim.display.toolpath {
        paint_toolpath(sim, painter, proj, &t);
    }
    if let Some((oi, _, tip)) = tool
        && sim.display.spindle
    {
        paint_spindle(sim, &sim.ops[oi].tool, sim.tool_axes(oi), tip, painter, proj, &t);
    }
}

/// A colour for operation (or tool) `k`, from the theme's accents.
fn palette(t: &solidcraft_theme::Tokens, k: usize) -> Color32 {
    let list = [t.form_success, t.accent, t.axis_y, t.warning, t.axis_z, t.axis_x];
    list[k % list.len()]
}

/// How far `p` is from the eye along the view: larger is farther. Measured along the camera's
/// own ray through the middle of the view, not by the projected depth, whose direction depends
/// on the renderer (a reversed depth drew the far walls over the stock and hid the near ones).
fn depth(proj: &crate::viewport::Proj, p: P3) -> f64 {
    let (o, d) = proj.ray(proj.rect.center());
    cam::plane::dot3([p[0] - o.x, p[1] - o.y, p[2] - o.z], [d.x, d.y, d.z])
}

/// The stock as a field of columns, one per node, drawn far to near: each column's top in the
/// colour of what cut it, and its sides that face the eye where the neighbour is lower. Two
/// meshes: the columns farther than `split` (the tool's depth), then the nearer ones.
fn paint_stock(sim: &Sim, proj: &crate::viewport::Proj, t: &solidcraft_theme::Tokens, split: Option<(P3, P3, f64)>) -> [egui::epaint::Mesh; 2] {
    // The tool's depth beside a point: its axis's nearest point to it, along the axis only.
    let tool_depth = |p: P3| -> Option<f64> {
        let (tip, up, reach) = split?;
        let along = ((p[0] - tip[0]) * up[0] + (p[1] - tip[1]) * up[1] + (p[2] - tip[2]) * up[2]).clamp(0.0, reach);
        Some(depth(proj, std::array::from_fn(|i| tip[i] + up[i] * along)))
    };
    let mut meshes: [egui::epaint::Mesh; 2] = Default::default();
    let g = sim.map.grid;
    if g.nx == 0 || g.ny == 0 {
        return meshes;
    }
    // Solid unless Transparent is ticked: opaque even where a token colour has some alpha.
    let clear = sim.display.stock_clear;
    let look = |c: Color32| if clear { c.gamma_multiply(0.35) } else { c.to_opaque() };
    // The uncut stock in a warm wood tone (between the panel and the warning colour), so it
    // stands out from the background as Fusion's does; cut faces take their operation's colour.
    let mix = |a: Color32, b: Color32, f: f32| -> Color32 {
        let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
    };
    let uncut = look(mix(t.panel, t.warning, 0.35));
    let part = sim.part.as_ref().filter(|(made, _)| sim.display.colour == 3 && *made == sim.display.accuracy).map(|(_, p)| p);
    let colour_of = |k: usize| -> Color32 {
        // Comparison: on the part green, stock left over it blue, cut into it red.
        if let Some(part) = part {
            let (z, p) = (sim.map.z.get(k).copied().unwrap_or(0.0), part.z.get(k).copied().unwrap_or(part.bottom));
            let colour = if p <= part.bottom + 1e-9 {
                return uncut;
            } else if z < p - 0.01 {
                t.error
            } else if z > p + 0.01 {
                t.accent
            } else {
                t.form_success
            };
            return look(colour);
        }
        let by = sim.by.get(k).copied().unwrap_or(0);
        if by == 0 || sim.display.colour == 0 {
            return uncut;
        }
        let oi = usize::from(by - 1);
        let index = if sim.display.colour == 2 { sim.ops.get(oi).map_or(oi, |op| op.tool.number as usize) } else { oi };
        look(palette(t, index))
    };
    let (hx, hy) = (g.step[0] / 2.0, g.step[1] / 2.0);
    // Each node's column: half a step round it, cut at the stock's outline, so the stock shows
    // its true size (an edge node's half a step outside made it larger, and a tool running
    // alongside a wall looked buried in it).
    let (x_min, x_max, y_min, y_max) = (g.x(0), g.x(g.nx.saturating_sub(1)), g.y(0), g.y(g.ny.saturating_sub(1)));
    let cell = |i: usize, j: usize| -> (f64, f64, f64, f64) {
        let (x, y) = (g.x(i), g.y(j));
        if g.nx < 2 || g.ny < 2 {
            return (x - hx, x + hx, y - hy, y + hy);
        }
        ((x - hx).max(x_min), (x + hx).min(x_max), (y - hy).max(y_min), (y + hy).min(y_max))
    };
    let bottom = sim.map.bottom;
    let mut order: Vec<(f64, usize, usize)> = Vec::with_capacity(g.nodes());
    for j in 0..g.ny {
        for i in 0..g.nx {
            let k = g.index(i, j);
            order.push((depth(proj, sim.world([g.x(i), g.y(j), sim.map.z[k]])), i, j));
        }
    }
    // Far first.
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let screen = |p: P3| proj.to_screen_xyz(sim.world(p));
    let quad = |mesh: &mut egui::epaint::Mesh, corners: [P3; 4], colour: Color32| {
        let pts: Option<Vec<Pos2>> = corners.iter().map(|c| screen(*c)).collect();
        let Some(pts) = pts else { return };
        let base = mesh.vertices.len() as u32;
        for p in pts {
            mesh.colored_vertex(p, colour);
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    };
    // Whether a wall at `c` with outward normal `n` (in X and Y) faces the camera: a point just
    // outside it is nearer than the wall. Asked of the camera itself, not of the corners' turn
    // on screen, which a mirrored view reverses (that drew the far walls and hid the near ones).
    let facing = |c: P3, n: [f64; 2]| {
        let e = hx.max(hy).max(1e-6);
        depth(proj, sim.world([c[0] + n[0] * e, c[1] + n[1] * e, c[2]])) < depth(proj, sim.world(c))
    };
    // Above or below the stock: the tops face the eye only from above, the bottom only from
    // below (a view from underneath drew every top through where the bottom belongs).
    let mid = [(g.x(0) + g.x(g.nx - 1)) / 2.0, (g.y(0) + g.y(g.ny - 1)) / 2.0, bottom];
    let from_below = depth(proj, sim.world([mid[0], mid[1], mid[2] - 1.0])) < depth(proj, sim.world(mid));
    for &(d, i, j) in &order {
        let k = g.index(i, j);
        let z = sim.map.z[k];
        if z <= bottom + 1e-9 {
            continue;
        }
        let top = sim.world([g.x(i), g.y(j), sim.map.z[k]]);
        let mesh = &mut meshes[usize::from(tool_depth(top).is_some_and(|s| d < s))];
        let (x, y) = (g.x(i), g.y(j));
        let (xl, xh, yl, yh) = cell(i, j);
        let colour = colour_of(k);
        // The four sides: down to the neighbour, or to the stock's bottom at the edge.
        let neighbours = [
            (i.checked_sub(1).map(|i| g.index(i, j)), [[xl, yh], [xl, yl]], [-1.0, 0.0]),
            ((i + 1 < g.nx).then(|| g.index(i + 1, j)), [[xh, yl], [xh, yh]], [1.0, 0.0]),
            (j.checked_sub(1).map(|j| g.index(i, j)), [[xl, yl], [xh, yl]], [0.0, -1.0]),
            ((j + 1 < g.ny).then(|| g.index(i, j + 1)), [[xh, yh], [xl, yh]], [0.0, 1.0]),
        ];
        for (n, [a, b], normal) in neighbours {
            let low = n.map_or(bottom, |n| sim.map.z[n]);
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (z + low) / 2.0];
            if low < z - 1e-6 && facing(mid, normal) {
                // A wall is made by the cut beside it, so it takes that cut's colour; the stock's
                // own outside below a cut is uncut (it drew the first pass's colour down to the
                // stock's bottom, as if cut right through).
                let side = shade(n.map_or(uncut, colour_of), if normal[0] != 0.0 { 0.72 } else { 0.6 });
                quad(mesh, [[a[0], a[1], z], [b[0], b[1], z], [b[0], b[1], low], [a[0], a[1], low]], side);
            }
        }
        let up = depth(proj, sim.world([x, y, z + 1.0])) < depth(proj, sim.world([x, y, z]));
        if up {
            // Lit by its slope (from the neighbours' heights), so ball and bull-nose scallops,
            // ramps and the steps between passes show as they would on the part.
            let h = |di: isize, dj: isize| {
                let (ii, jj) = (i as isize + di, j as isize + dj);
                if ii < 0 || jj < 0 || ii >= g.nx as isize || jj >= g.ny as isize {
                    return z;
                }
                let n = sim.map.z[g.index(ii as usize, jj as usize)];
                if n <= bottom + 1e-9 { z } else { n }
            };
            let gx = (h(1, 0) - h(-1, 0)) / (2.0 * g.step[0].max(1e-9));
            let gy = (h(0, 1) - h(0, -1)) / (2.0 * g.step[1].max(1e-9));
            let n = [-gx, -gy, 1.0];
            let len = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
            let light = [-0.35, -0.45, 0.82];
            let lambert = ((n[0] * light[0] + n[1] * light[1] + n[2] * light[2]) / len).clamp(0.0, 1.0);
            let lit = shade(colour, (0.55 + 0.55 * lambert) as f32);
            quad(mesh, [[xl, yl, z], [xh, yl, z], [xh, yh, z], [xl, yh, z]], lit);
        }
    }
    // Seen from below, the stock's flat bottom is nearest of all: drawn last, over the walls
    // behind it, with holes where an operation cut right through.
    if from_below {
        let under = shade(uncut, 0.55);
        for &(_, i, j) in &order {
            if sim.map.z[g.index(i, j)] <= bottom + 1e-9 {
                continue;
            }
            let (xl, xh, yl, yh) = cell(i, j);
            quad(&mut meshes[1], [[xl, yl, bottom], [xl, yh, bottom], [xh, yh, bottom], [xh, yl, bottom]], under);
        }
    }
    meshes
}

fn paint_toolpath(sim: &Sim, painter: &egui::Painter, proj: &crate::viewport::Proj, t: &solidcraft_theme::Tokens) {
    let current = sim.at(sim.time).map(|(oi, _, _)| oi);
    let tail = (sim.total * 0.05).max(1.0);
    for (oi, op) in sim.ops.iter().enumerate() {
        if sim.display.mode == 3 && current != Some(oi) {
            continue;
        }
        let mut last: Option<Pos2> = None;
        for &(p, at, rapid) in &op.samples {
            let shown = match sim.display.mode {
                1 => at <= sim.time,
                2 => at >= sim.time,
                4 => at <= sim.time && at >= sim.time - tail,
                _ => true,
            };
            let here = if shown { proj.to_screen_xyz(sim.world(p)) } else { None };
            if let (Some(a), Some(b)) = (last, here) {
                let colour = if rapid { t.warning } else { t.accent };
                painter.line_segment([a, b], Stroke::new(if rapid { 1.0 } else { 1.5 }, colour));
            }
            last = here;
        }
    }
}

/// Fabrication: what a cutter has cut so far, drawn on the sheet's top as Fusion's cutting
/// simulation draws it, flat (2D) and as wide as the kerf, in the operation's colour.
fn paint_kerf(sim: &Sim, painter: &egui::Painter, proj: &crate::viewport::Proj, t: &solidcraft_theme::Tokens) {
    let top = sim.max[2];
    for (oi, op) in sim.ops.iter().enumerate() {
        let Some(kerf) = op.kerf else { continue };
        let colour = palette(t, oi);
        let mut last: Option<P3> = None;
        for &(p, at, rapid) in &op.samples {
            if at > sim.time {
                break;
            }
            let flat = [p[0], p[1], top];
            if let (Some(a), false) = (last, rapid) {
                let (Some(sa), Some(sb)) = (proj.to_screen_xyz(sim.world(a)), proj.to_screen_xyz(sim.world(flat))) else {
                    last = Some(flat);
                    continue;
                };
                // The kerf's width on screen, measured across the move where it starts.
                let (dx, dy) = (flat[0] - a[0], flat[1] - a[1]);
                let len = dx.hypot(dy);
                let width = if len > 1e-9 {
                    let side = [a[0] - dy / len * kerf, a[1] + dx / len * kerf, top];
                    proj.to_screen_xyz(sim.world(side)).map_or(1.0, |s| s.distance(sa))
                } else {
                    1.0
                };
                painter.line_segment([sa, sb], Stroke::new(width.max(1.0), colour));
            }
            last = Some(flat);
        }
    }
}

/// The tool at its tip: flutes, shaft and an original two-step holder, as cylinders along the
/// tool axis.
#[allow(clippy::too_many_arguments)]
fn paint_tool(sim: &Sim, tool: &Tool, axes: [P3; 3], tip: P3, painter: &egui::Painter, proj: &crate::viewport::Proj, t: &solidcraft_theme::Tokens) {
    let r = (tool.diameter / 2.0).max(0.1);
    let flute = tool.flute_length.max(r);
    let stick = tool.length.max(flute);
    let alpha = if sim.display.tool_clear { 0.4 } else { 1.0 };
    let mut parts: Vec<(f64, f64, f64, Color32)> = vec![(0.0, flute, r, t.warning)];
    if sim.display.tool_part >= 1 {
        parts.push((flute, stick, r, t.text_dim));
    }
    if sim.display.tool_part >= 2 {
        let nut = r * 2.4;
        let body = r * 3.4;
        parts.push((stick, stick + nut * 0.9, nut, shade(t.accent, 0.8)));
        parts.push((stick + nut * 0.9, stick + nut * 0.9 + body * 1.2, body, t.accent));
    }
    let [ax, ay, az] = axes;
    let world_tip = sim.world(tip);
    for (z0, z1, radius, colour) in parts {
        let ring = |h: f64| -> Vec<Pos2> {
            (0..24)
                .filter_map(|k| {
                    let u = k as f64 / 24.0 * std::f64::consts::TAU;
                    let p: P3 = std::array::from_fn(|i| world_tip[i] + radius * (u.cos() * ax[i] + u.sin() * ay[i]) + h * az[i]);
                    proj.to_screen_xyz(p)
                })
                .collect()
        };
        let (low, high) = (ring(z0), ring(z1));
        if low.len() < 3 || high.len() < 3 {
            continue;
        }
        let hull = convex_hull(low.iter().chain(&high).copied().collect());
        painter.add(egui::Shape::convex_polygon(hull, colour.gamma_multiply(alpha), Stroke::new(1.0, shade(colour, 0.6).gamma_multiply(alpha))));
        // Lit round its side: each strip by how it faces the light, the side toward the light
        // brightest, as a turned metal part looks.
        let light = [-0.5, -0.7, 0.5];
        let eye = |u: f64| -> P3 { std::array::from_fn(|i| world_tip[i] + radius * (u.cos() * ax[i] + u.sin() * ay[i])) };
        let lifted = |p: P3, h: f64| -> P3 { std::array::from_fn(|i| p[i] + h * az[i]) };
        let mut strips = egui::epaint::Mesh::default();
        for k in 0..24 {
            let (u0, u1) = (k as f64 / 24.0 * std::f64::consts::TAU, (k + 1) as f64 / 24.0 * std::f64::consts::TAU);
            let um = (u0 + u1) / 2.0;
            let n: P3 = std::array::from_fn(|i| um.cos() * ax[i] + um.sin() * ay[i]);
            // Only the strips facing the eye.
            let mid = eye(um);
            let out: P3 = std::array::from_fn(|i| mid[i] + n[i] * radius * 0.5);
            if depth(proj, out) > depth(proj, mid) {
                continue;
            }
            let lambert = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0) as f32;
            let c = shade(colour, 0.6 + 0.6 * lambert).gamma_multiply(alpha);
            let pts = [lifted(eye(u0), z0), lifted(eye(u1), z0), lifted(eye(u1), z1), lifted(eye(u0), z1)];
            let screen: Option<Vec<Pos2>> = pts.iter().map(|p| proj.to_screen_xyz(*p)).collect();
            if let Some(q) = screen {
                let base = strips.vertices.len() as u32;
                for p in q {
                    strips.colored_vertex(p, c);
                }
                strips.add_triangle(base, base + 1, base + 2);
                strips.add_triangle(base, base + 2, base + 3);
            }
        }
        painter.add(egui::Shape::mesh(strips));
        // The flutes: helices that turn with the spindle while the program plays.
        if z0 == 0.0 {
            for f in 0..tool.flutes.clamp(1, 6) {
                let start = sim.spin + f as f64 / f64::from(tool.flutes.clamp(1, 6)) * std::f64::consts::TAU;
                let line: Vec<Pos2> = (0..=12)
                    .filter_map(|k| {
                        let h = z1 * k as f64 / 12.0;
                        let u = start - h / (radius * 3.0).max(1e-3);
                        let p = eye(u);
                        let n: P3 = std::array::from_fn(|i| u.cos() * ax[i] + u.sin() * ay[i]);
                        let out: P3 = std::array::from_fn(|i| p[i] + n[i] * radius * 0.5);
                        (depth(proj, out) < depth(proj, p)).then(|| lifted(p, h)).and_then(|p| proj.to_screen_xyz(p))
                    })
                    .collect();
                if line.len() > 1 {
                    painter.add(egui::Shape::line(line, Stroke::new(1.5, shade(colour, 0.45).gamma_multiply(alpha))));
                }
            }
        }
        painter.add(egui::Shape::convex_polygon(convex_hull(high), shade(colour, 1.15).gamma_multiply(alpha), Stroke::NONE));
    }
}

/// `c` darker (or lighter, above 1) with its opacity kept: `linear_multiply` scales the alpha
/// too, which left solid stock see-through.
fn shade(c: Color32, f: f32) -> Color32 {
    let m = |x: u8| (f32::from(x) * f).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(m(c.r()), m(c.g()), m(c.b()), c.a())
}

/// The chips flying off the cutter, in the stock's colour, fading as they fall.
fn paint_chips(sim: &Sim, painter: &egui::Painter, proj: &crate::viewport::Proj, t: &solidcraft_theme::Tokens) {
    if !sim.display.stock {
        return;
    }
    let colour = shade(t.warning, 0.8);
    for c in &sim.chips {
        if let Some(p) = proj.to_screen_xyz(sim.world(c.at)) {
            let fade = (c.life / 0.9).clamp(0.0, 1.0);
            painter.circle_filled(p, 1.2 + 1.3 * fade, colour.gamma_multiply(0.4 + 0.6 * fade));
        }
    }
}

/// A speed as the slider shows it: whole multiples from 1×, two places below.
fn shown_speed(v: f64) -> f64 {
    if v >= 1.0 { v.round() } else { (v * 100.0).round() / 100.0 }
}

fn cross2(a: egui::Vec2, b: egui::Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// The spindle's turn (clockwise seen from above) as an arrow round the tool, above its flutes.
#[allow(clippy::too_many_arguments)]
fn paint_spindle(
    sim: &Sim,
    tool: &Tool,
    axes: [P3; 3],
    tip: P3,
    painter: &egui::Painter,
    proj: &crate::viewport::Proj,
    t: &solidcraft_theme::Tokens,
) {
    let r = (tool.diameter / 2.0).max(0.1) * 2.0;
    let h = tool.flute_length.max(r) * 1.05;
    let [ax, ay, az] = axes;
    let at = sim.world(tip);
    // Clockwise from above: the angle falls.
    let points: Vec<Pos2> = (0..=20)
        .filter_map(|k| {
            let u = std::f64::consts::FRAC_PI_2 - k as f64 / 20.0 * std::f64::consts::PI * 1.5;
            let p: P3 = std::array::from_fn(|i| at[i] + r * (u.cos() * ax[i] + u.sin() * ay[i]) + h * az[i]);
            proj.to_screen_xyz(p)
        })
        .collect();
    if points.len() < 3 {
        return;
    }
    let stroke = Stroke::new(2.0, t.error);
    painter.add(egui::Shape::line(points.clone(), stroke));
    let (a, b) = (points[points.len() - 2], points[points.len() - 1]);
    let way = egui::Vec2::from(cam::plane::unit_f32((b - a).into()));
    if way.x.is_finite() && way.y.is_finite() {
        let side = vec2(-way.y, way.x) * 5.0;
        painter.add(egui::Shape::convex_polygon(vec![b + way * 8.0, b - side, b + side], t.error, Stroke::NONE));
    }
}

/// The convex hull of points on the screen, counter-clockwise (monotone chain).
fn convex_hull(mut pts: Vec<Pos2>) -> Vec<Pos2> {
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: Pos2, a: Pos2, b: Pos2| cross2(a - o, b - o);
    let mut lower: Vec<Pos2> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<Pos2> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply() -> Value {
        let tool = Tool {
            number: 1,
            name: "6 mm".into(),
            shape: cam::tool::ToolShape::FlatEndMill,
            diameter: 6.0,
            flute_length: 20.0,
            length: 30.0,
            flutes: 2,
            cutting: None,
        };
        serde_json::json!({
            "setup": 1, "origin": [0.0, 0.0, 0.0], "axes": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            "stock": { "min": [0.0, 0.0, -10.0], "max": [40.0, 20.0, 0.0] }, "seconds": 3.0,
            "operations": [{
                "id": 7, "name": "Slot", "ok": true, "tool": tool,
                "moves": [
                    { "kind": "rapid", "to": [5.0, 10.0, 5.0] },
                    { "kind": "line", "to": [5.0, 10.0, -2.0], "feed": 100.0 },
                    { "kind": "line", "to": [35.0, 10.0, -2.0], "feed": 600.0 },
                ],
                "times": [0.0, 1.0, 3.0],
            }],
        })
    }

    /// An operation with its own work axes (3+2 indexed) has its tool drawn along them (here
    /// from the front: Z along -Y), and leaves the height map as it was.
    #[test]
    fn a_tilted_operation_is_drawn_along_its_axes_and_cuts_nothing_yet() {
        let mut r = reply();
        r["operations"][0]["axes"] = serde_json::json!([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]);
        let mut sim = Sim::from_reply(&r).unwrap();
        assert_eq!(sim.tool_axes(0), [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]);
        assert_eq!(Sim::from_reply(&reply()).unwrap().tool_axes(0), sim.axes);
        sim.time = sim.total;
        sim.cut_to_playhead();
        assert_eq!(sim.map.height_at(20.0, 10.0), Some(0.0));
        assert!(sim.collisions.is_empty());
    }

    /// Played to the end, the slot is cut and coloured by its operation; going back to the start
    /// puts the stock back as it was.
    #[test]
    fn playing_cuts_the_stock_and_going_back_puts_it_back() {
        let mut sim = Sim::from_reply(&reply()).unwrap();
        sim.time = sim.total;
        sim.cut_to_playhead();
        let z = sim.map.height_at(20.0, 10.0).unwrap();
        assert!((z + 2.0).abs() < 1e-6, "{z}");
        let k = sim.map.grid.nearest(20.0, 10.0).map(|(i, j)| sim.map.grid.index(i, j)).unwrap();
        assert_eq!(sim.by[k], 1);
        assert!((sim.map.height_at(20.0, 1.0).unwrap()).abs() < 1e-6, "outside the slot is uncut");
        sim.time = 0.0;
        sim.cut_to_playhead();
        assert!(sim.map.height_at(20.0, 10.0).unwrap().abs() < 1e-6);
    }

    /// A rapid through the stock is a collision, found when the playhead passes it.
    #[test]
    fn a_rapid_into_the_stock_is_a_collision() {
        let mut r = reply();
        r["operations"][0]["moves"][2] = serde_json::json!({ "kind": "rapid", "to": [35.0, 10.0, -2.0] });
        let mut sim = Sim::from_reply(&r).unwrap();
        sim.time = sim.total;
        sim.cut_to_playhead();
        assert_eq!(sim.collisions.len(), 1, "{:?}", sim.collisions);
        assert!((sim.collisions[0].0 - 3.0).abs() < 1e-9);
        assert!(sim.removed() > 0.0);
        assert_eq!(sim.stats[0].moves, 3);
    }

    /// A holder wider than the tool, 1 mm above its tip, meets the stock when the tool goes in
    /// 2 mm.
    #[test]
    fn a_holder_that_reaches_the_stock_is_a_collision() {
        let mut r = reply();
        r["operations"][0]["holder"] = serde_json::json!({ "diameter": 20.0, "length": 30.0, "stick_out": 1.0 });
        let mut sim = Sim::from_reply(&r).unwrap();
        sim.time = sim.total;
        sim.cut_to_playhead();
        assert!(sim.collisions.iter().any(|(_, what)| what.contains("holder")), "{:?}", sim.collisions);
    }

    /// Halfway along the cut, the tool's tip is halfway and only the first half is cut.
    #[test]
    fn the_tool_is_where_the_playhead_says() {
        let mut sim = Sim::from_reply(&reply()).unwrap();
        sim.time = 2.0;
        let (oi, mi, tip) = sim.at(2.0).unwrap();
        assert_eq!((oi, mi), (0, 2));
        assert!((tip[0] - 20.0).abs() < 1e-9);
        sim.cut_to_playhead();
        assert!((sim.map.height_at(10.0, 10.0).unwrap() + 2.0).abs() < 1e-6);
        assert!(sim.map.height_at(30.0, 10.0).unwrap().abs() < 1e-6);
        assert_eq!(sim.step(true), 3.0);
        assert_eq!(sim.step(false), 1.0);
    }
}
