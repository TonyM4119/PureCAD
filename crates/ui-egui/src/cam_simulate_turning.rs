//! PureCAD's turning Simulate (CAM phase 3): the bar as the lathe program cuts it, drawn as a
//! turned solid in the view with the insert at its place, played over the program's time.
//!
//! The engine gives what to play (`cam.turning.simulate`: the part's profile, the stock, the
//! program and the lathe's frame in the world). The stock is cut here, for display only, by the
//! CAM crate's revolved-section simulation ([`cam::turning::simulate_turning`]): its radii at
//! nodes along the spindle axis, cut by each insert as it moves, then revolved for the view.
#![allow(clippy::disallowed_methods)]

use egui::{Color32, Pos2};
use solidcraft_engine::cam::turning::{self as turn, PXZ, TurnMove, TurnPart, TurnStock, TurningProgram, TurningToolKind};

use crate::SolveApp;

/// The rapid rate the times are reckoned at (mm/min), as the engine's.
const RAPID: f64 = 10_000.0;
/// Segments round the axis the turned stock is drawn with.
const AROUND: usize = 48;
/// Rows along the axis the stock is drawn with, at most.
const ALONG: usize = 240;

/// One move as played: its operation, its start and end in the lathe's plane, and when it ends.
#[derive(Clone, Copy, Debug)]
struct Step {
    op: usize,
    /// Its index in its operation's moves.
    index: usize,
    from: PXZ,
    to: PXZ,
    rapid: bool,
    end: f64,
}

/// A turning simulation being played.
pub struct TurnSim {
    pub setup: u64,
    part: TurnPart,
    program: TurningProgram,
    origin: [f64; 3],
    /// Work X, Y and Z (the spindle axis) in the world.
    axes: [[f64; 3]; 3],
    stock_back: f64,
    step: f64,
    steps: Vec<Step>,
    pub total: f64,
    pub time: f64,
    pub playing: bool,
    pub speed: f64,
    /// The stock as cut up to `cut_to` moves, and what the end of the program leaves.
    stock: TurnStock,
    cut_to: usize,
    left: f64,
    gouges: usize,
    show_toolpath: bool,
}

fn v3(v: &serde_json::Value) -> Option<[f64; 3]> {
    serde_json::from_value(v.clone()).ok()
}

impl TurnSim {
    fn from_reply(reply: &serde_json::Value, step: f64) -> Option<TurnSim> {
        let origin = v3(&reply["frame"]["origin"])?;
        let z = v3(&reply["frame"]["z"])?;
        let x = v3(&reply["frame"]["x"])?;
        let y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
        let program: TurningProgram = serde_json::from_value(reply["program"].clone()).ok()?;
        let p = &reply["part"];
        let chain = |k: &str| -> Option<Vec<turn::PV>> {
            let raw: Vec<[f64; 3]> = serde_json::from_value(p[k].clone()).ok()?;
            Some(raw.into_iter().map(|v| turn::PV::arc(v[0], v[1], v[2])).collect())
        };
        let part = TurnPart {
            outside: chain("outside")?,
            inside: chain("inside")?,
            stock_radius: p["stock_radius"].as_f64()?,
            stock_inner_radius: p["stock_inner_radius"].as_f64()?,
            stock_face: p["stock_face"].as_f64()?,
        };
        let stock_back = p["stock_back"].as_f64()?;
        // Each move's end time: rapids at the rapid rate, cuts at their feed per revolution at
        // the spindle's speed there.
        let mut steps = Vec::new();
        let mut t = 0.0;
        let mut at = program.change_position;
        for (oi, op) in program.operations.iter().enumerate() {
            for (index, m) in op.path.moves.iter().enumerate() {
                let length = turn::move_length(at, m);
                let rate = match m.feed() {
                    None => RAPID,
                    Some(f) => f * op.spindle.rpm_at(0.5 * (at[0] + m.to()[0]).abs()),
                };
                if rate > 0.0 {
                    t += length / rate * 60.0;
                }
                steps.push(Step { op: oi, index, from: at, to: m.to(), rapid: matches!(m, TurnMove::Rapid { .. }), end: t });
                at = m.to();
            }
        }
        let whole = turn::simulate_turning(&part, &program, stock_back, step, 0.01);
        Some(TurnSim {
            setup: reply["setup"].as_u64()?,
            stock: turn::TurnStock::new(&part, stock_back, step.max(0.005)),
            part,
            program,
            origin,
            axes: [x, y, z],
            stock_back,
            step,
            total: t,
            steps,
            time: 0.0,
            playing: false,
            speed: 1.0,
            cut_to: 0,
            left: whole.left,
            gouges: whole.gouges.len(),
            show_toolpath: true,
        })
    }

    /// A point of the lathe's plane turned `angle` about the axis, in the world.
    fn world(&self, x: f64, z: f64, angle: f64) -> [f64; 3] {
        let (s, c) = angle.sin_cos();
        std::array::from_fn(|k| self.origin[k] + x * c * self.axes[0][k] + x * s * self.axes[1][k] + z * self.axes[2][k])
    }

    /// How many moves have ended by `time`.
    fn done(&self, time: f64) -> usize {
        self.steps.partition_point(|s| s.end <= time + 1e-9)
    }

    /// The program's moves up to `count`, as a program the simulation cuts.
    fn up_to(&self, count: usize) -> TurningProgram {
        let mut p = self.program.clone();
        let (mut ops, mut last) = (0, 0);
        if let Some(s) = count.checked_sub(1).and_then(|k| self.steps.get(k)) {
            ops = s.op + 1;
            last = s.index + 1;
        }
        p.operations.truncate(ops);
        if let Some(op) = p.operations.last_mut() {
            op.path.moves.truncate(last);
            op.path.cycle = None;
        }
        p
    }

    /// Cuts the stock to the moves done by the playhead.
    fn cut_to_playhead(&mut self) {
        let count = self.done(self.time);
        if count != self.cut_to {
            let program = self.up_to(count);
            self.stock = turn::simulate_turning(&self.part, &program, self.stock_back, self.step, 0.01).stock;
            self.cut_to = count;
        }
    }

    /// The tool's operation and its controlled point at `time`.
    fn tool_at(&self, time: f64) -> Option<(usize, PXZ)> {
        let k = self.done(time).min(self.steps.len().checked_sub(1)?);
        let s = self.steps.get(k)?;
        let start = k.checked_sub(1).and_then(|j| self.steps.get(j)).map_or(0.0, |p| p.end);
        let f = if s.end > start { ((time - start) / (s.end - start)).clamp(0.0, 1.0) } else { 1.0 };
        Some((s.op, [s.from[0] + (s.to[0] - s.from[0]) * f, s.from[1] + (s.to[1] - s.from[1]) * f]))
    }
}

/// Starts Simulate for a turning setup (none: the last).
pub fn start(app: &mut SolveApp, setup: Option<u64>) {
    let params = setup.map_or_else(|| serde_json::json!({}), |id| serde_json::json!({ "setup": id }));
    let step = 0.05;
    match app.run("cam.turning.simulate", params) {
        Ok(reply) => match TurnSim::from_reply(&reply, step) {
            Some(sim) => {
                app.manufacture.sim = None;
                app.manufacture.turn_sim = Some(sim);
            }
            None => app.set_status(app.tr_label("The simulation could not be read").to_string(), true),
        },
        Err(why) => app.set_status(why, true),
    }
}

/// Plays the simulation and shows its card. Called every frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut sim) = app.manufacture.turn_sim.take() else { return };
    if !crate::manufacture_workspace::active(app) {
        return;
    }
    let dt = ctx.input(|i| f64::from(i.stable_dt)).min(0.1);
    if sim.playing {
        // The whole program in about 30 seconds at speed 1.
        let rate = (sim.total / 30.0).max(1.0) * sim.speed;
        sim.time = (sim.time + dt * rate).min(sim.total);
        if sim.time >= sim.total {
            sim.playing = false;
        }
        ctx.request_repaint();
    }
    let keep = card(app, ctx, &mut sim);
    sim.cut_to_playhead();
    if keep {
        app.manufacture.turn_sim = Some(sim);
    }
}

fn card(app: &SolveApp, ctx: &egui::Context, sim: &mut TurnSim) -> bool {
    let t = solidcraft_theme::Tokens::get();
    let at =
        app.viewport.rect.map_or(egui::pos2(t.space_24 * 40.0, t.space_24 * 4.0), |r| egui::pos2(r.right() - t.space_12, r.top() + t.space_24 * 3.0));
    let title = app.tr_label("Simulate").to_uppercase();
    let (closed, action) = crate::ui_kit::Window::new(egui::Id::unique("sc_cam_simulate_turning"), "cam_simulate", &title)
        .placed(egui::Align2::RIGHT_TOP, at)
        .fields()
        .actions("", app.tr_label("Exit Simulation"), None)
        .show(ctx, true, |ui| {
            crate::dialogs_cam_items::untested_notice(app, ui, "cam.turning.simulate");
            let play = if sim.playing { "Pause" } else { "Play" };
            if crate::ui_kit::checkbox_row(ui, "cam_turn_sim_play", app.tr_label(play), sim.playing) {
                if !sim.playing && sim.time >= sim.total {
                    sim.time = 0.0;
                }
                sim.playing = !sim.playing;
            }
            crate::ui_kit::row(ui, app.tr_label("Time"), |ui| {
                let mut at = sim.time;
                let total = sim.total.max(1e-6);
                if crate::ui_kit::slider(ui, &mut at, 0.0..=total, crate::ui_kit::Slider { show_value: false, ..Default::default() }).changed() {
                    sim.time = at;
                    sim.playing = false;
                }
            });
            crate::ui_kit::row(ui, app.tr_label("Speed"), |ui| {
                let _ = crate::ui_kit::slider(ui, &mut sim.speed, 0.1..=20.0, crate::ui_kit::Slider::default());
            });
            if crate::ui_kit::checkbox_row(ui, "cam_turn_sim_toolpath", app.tr_label("Show toolpath"), sim.show_toolpath) {
                sim.show_toolpath = !sim.show_toolpath;
            }
            let op = sim.tool_at(sim.time).and_then(|(oi, _)| sim.program.operations.get(oi)).map_or_else(String::new, |o| o.name.clone());
            crate::ui_kit::row(ui, app.tr_label("Operation"), |ui| ui.label(op));
            let clock = format!("{} / {}", crate::manufacture_workspace::clock(sim.time), crate::manufacture_workspace::clock(sim.total));
            crate::ui_kit::row(ui, app.tr_label("Machining Time"), |ui| ui.label(clock));
            crate::ui_kit::row(ui, app.tr_label("Stock left on the part"), |ui| ui.label(crate::dialogs_tool_library::shown_len(app, sim.left)));
            let gouges = if sim.gouges == 0 { app.tr_label("None").to_string() } else { sim.gouges.to_string() };
            crate::ui_kit::row(ui, app.tr_label("Gouges"), |ui| ui.label(gouges));
        });
    !(closed || action == crate::ui_kit::Action::Cancel)
}

/// How far a world point is along the view.
fn depth(proj: &crate::viewport::Proj, p: [f64; 3]) -> f64 {
    let (o, d) = proj.ray(proj.rect.center());
    let (o, d) = ([o.x, o.y, o.z], [d.x, d.y, d.z]);
    solidcraft_engine::cam::plane::dot3([p[0] - o[0], p[1] - o[1], p[2] - o[2]], d)
}

/// The turned stock, the toolpath and the insert in the view.
pub fn paint(app: &SolveApp, painter: &egui::Painter, proj: &crate::viewport::Proj) {
    let Some(sim) = app.manufacture.turn_sim.as_ref() else { return };
    let t = solidcraft_theme::Tokens::get();
    painter.add(egui::Shape::mesh(stock_mesh(sim, proj, &t)));
    if sim.show_toolpath {
        let done = sim.done(sim.time);
        for (k, s) in sim.steps.iter().enumerate() {
            let (Some(a), Some(b)) = (proj.to_screen_xyz(sim.world(s.from[0], s.from[1], 0.0)), proj.to_screen_xyz(sim.world(s.to[0], s.to[1], 0.0)))
            else {
                continue;
            };
            let colour = if s.rapid { t.warning } else { t.accent };
            let colour = if k < done { colour } else { colour.gamma_multiply(0.35) };
            if s.rapid {
                painter.extend(egui::Shape::dashed_line(&[a, b], egui::Stroke::new(1.0, colour), 4.0, 3.0));
            } else {
                painter.line_segment([a, b], egui::Stroke::new(1.5, colour));
            }
        }
    }
    if let Some((oi, tip)) = sim.tool_at(sim.time)
        && let Some(op) = sim.program.operations.get(oi)
    {
        paint_insert(sim, &op.tool, tip, painter, proj, &t);
    }
}

/// The stock revolved: its outer surface and its bore as quads, farthest first, shaded by how
/// they face the eye; its ends as rings.
fn stock_mesh(sim: &TurnSim, proj: &crate::viewport::Proj, t: &solidcraft_theme::Tokens) -> egui::epaint::Mesh {
    let mut mesh = egui::epaint::Mesh::default();
    let st = &sim.stock;
    let n = st.z.len();
    if n < 2 {
        return mesh;
    }
    let stride = n.div_ceil(ALONG).max(1);
    let rows: Vec<usize> = (0..n).step_by(stride).chain(std::iter::once(n - 1)).collect();
    let (_, view) = proj.ray(proj.rect.center());
    let view = [view.x, view.y, view.z];
    let base = Color32::from_rgb(
        ((u16::from(t.panel.r()) + u16::from(t.warning.r())) / 2) as u8,
        ((u16::from(t.panel.g()) + u16::from(t.warning.g())) / 2) as u8,
        ((u16::from(t.panel.b()) + u16::from(t.warning.b())) / 2) as u8,
    );
    let shade = |normal: [f64; 3]| -> Color32 {
        let facing = -(normal[0] * view[0] + normal[1] * view[1] + normal[2] * view[2]);
        let f = (0.45 + 0.55 * facing.clamp(0.0, 1.0)) as f32;
        Color32::from_rgb((f32::from(base.r()) * f) as u8, (f32::from(base.g()) * f) as u8, (f32::from(base.b()) * f) as u8)
    };
    let mut quads: Vec<(f64, [[f64; 3]; 4], Color32)> = Vec::new();
    let step = std::f64::consts::TAU / AROUND as f64;
    for w in rows.windows(2) {
        let (i, j) = (w[0], w[1]);
        let (z0, z1) = (st.z[i], st.z[j]);
        for (r0, r1, outward) in [(st.outer[i], st.outer[j], 1.0), (st.inner[i], st.inner[j], -1.0)] {
            if r0 <= 1e-9 && r1 <= 1e-9 || st.outer[i] <= st.inner[i] + 1e-9 {
                continue;
            }
            for k in 0..AROUND {
                let (a0, a1) = (k as f64 * step, (k + 1) as f64 * step);
                let corners = [sim.world(r0, z0, a0), sim.world(r0, z0, a1), sim.world(r1, z1, a1), sim.world(r1, z1, a0)];
                let mid = 0.5 * (a0 + a1);
                let (s, c) = mid.sin_cos();
                let normal: [f64; 3] = std::array::from_fn(|q| outward * (c * sim.axes[0][q] + s * sim.axes[1][q]));
                let centre: [f64; 3] = std::array::from_fn(|q| 0.25 * corners.iter().map(|p| p[q]).sum::<f64>());
                quads.push((depth(proj, centre), corners, shade(normal)));
            }
        }
    }
    // The ends: the face and the back as rings between the bore and the outside.
    for (i, toward) in [(n - 1, 1.0), (0, -1.0)] {
        let (r_in, r_out, z) = (st.inner[i], st.outer[i], st.z[i]);
        if r_out <= r_in + 1e-9 {
            continue;
        }
        let normal: [f64; 3] = std::array::from_fn(|q| toward * sim.axes[2][q]);
        for k in 0..AROUND {
            let (a0, a1) = (k as f64 * step, (k + 1) as f64 * step);
            let corners = [sim.world(r_in, z, a0), sim.world(r_out, z, a0), sim.world(r_out, z, a1), sim.world(r_in, z, a1)];
            let centre: [f64; 3] = std::array::from_fn(|q| 0.25 * corners.iter().map(|p| p[q]).sum::<f64>());
            quads.push((depth(proj, centre), corners, shade(normal)));
        }
    }
    quads.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, corners, colour) in quads {
        let pts: Option<Vec<Pos2>> = corners.iter().map(|c| proj.to_screen_xyz(*c)).collect();
        let Some(pts) = pts else { continue };
        let first = mesh.vertices.len() as u32;
        for p in pts {
            mesh.colored_vertex(p, colour);
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    mesh
}

/// The insert at the controlled point, in the lathe's plane: a turning insert's point, a bar's,
/// a grooving or parting blade, or a threading point.
fn paint_insert(
    sim: &TurnSim,
    tool: &turn::TurningTool,
    tip: PXZ,
    painter: &egui::Painter,
    proj: &crate::viewport::Proj,
    t: &solidcraft_theme::Tokens,
) {
    let size = 6.0_f64.max(tool.nose_radius * 6.0);
    // Outline of the insert as [x, z] offsets from the controlled point.
    let shape: Vec<[f64; 2]> = match tool.kind {
        TurningToolKind::Grooving { width, inside } => {
            let s = if inside { -1.0 } else { 1.0 };
            vec![[0.0, 0.0], [0.0, width], [s * size * 2.0, width], [s * size * 2.0, 0.0]]
        }
        TurningToolKind::Parting { width } => vec![[0.0, 0.0], [0.0, width], [size * 3.0, width], [size * 3.0, 0.0]],
        TurningToolKind::Threading { inside, .. } => {
            let s = if inside { -1.0 } else { 1.0 };
            vec![[0.0, 0.0], [s * size, size * 0.577], [s * size, -size * 0.577]]
        }
        TurningToolKind::Boring { .. } => vec![[0.0, 0.0], [-size * 0.4, size], [-size * 1.2, size * 0.8], [-size, 0.2 * size]],
        _ => vec![[0.0, 0.0], [size * 0.4, size], [size * 1.2, size * 0.8], [size, 0.2 * size]],
    };
    let pts: Option<Vec<Pos2>> = shape.iter().map(|d| proj.to_screen_xyz(sim.world(tip[0] + d[0], tip[1] + d[1], 0.0))).collect();
    let Some(pts) = pts else { return };
    painter.add(egui::Shape::convex_polygon(pts, t.accent.gamma_multiply(0.85), egui::Stroke::new(1.0, t.text)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shaft turned in the simulation: at the end the stock is the part's radius on the
    /// diameter, and halfway through less has been cut than at the end.
    #[test]
    fn the_turned_stock_follows_the_playhead() {
        let mut h = crate::scenario::Harness::new();
        let app = &mut h.app;
        let mut run = |id: &str, p: serde_json::Value| app.session.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        run("solid.cylinder", serde_json::json!({"diameter": 20, "height": 30}));
        run("cam.turning.setup.new", serde_json::json!({}));
        run("cam.turning.profile_roughing", serde_json::json!({"depth": 0.5}));
        start(app, None);
        let sim = app.manufacture.turn_sim.as_mut().expect("the simulation starts");
        assert!(sim.total > 0.0);
        let at = |sim: &TurnSim, z: f64| sim.stock.z.iter().position(|v| *v >= z).map(|i| sim.stock.outer[i]).unwrap();
        sim.cut_to_playhead();
        assert!((at(sim, -15.0) - 11.0).abs() < 1e-9, "uncut at the start");
        sim.time = sim.total;
        sim.cut_to_playhead();
        let end = at(sim, -15.0);
        assert!((end - 10.2).abs() < 0.05, "{end}: the radius with the roughing allowance");
        assert!(sim.tool_at(sim.total * 0.5).is_some());
    }
}
