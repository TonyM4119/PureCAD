// SPDX-License-Identifier: MIT OR Apache-2.0
//! PureCAD: Mitcad's neutral B-rep bodies written as STEP (AP214) text, for PureCAD's own STEP
//! reader. Geometry is written exactly where STEP has the entity (planes, cylinders, cones,
//! spheres, tori, B-splines, extrusions, revolutions, offsets); rolling-ball blends take the
//! approximation the file stores; curves known only by points become degree-1 B-splines through
//! them. What cannot be written is left out with a warning, and a face that loses an edge or its
//! surface is left out with it.

use std::fmt::Write as _;

use mitcad_f3d::brep::{BSplineCurve, BSplineCurve2d, BSplineSurface, Body, Curve, Surface};

type P3 = [f64; 3];

/// An affine map `p' = m p + t` (rows of `m`), in millimetres, with its uniform scale.
#[derive(Clone, Copy, Debug)]
pub struct Affine {
    pub m: [[f64; 3]; 3],
    pub t: P3,
}

impl Affine {
    pub const IDENTITY: Affine = Affine { m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3] };

    /// `self` after `inner`: `p -> self(inner(p))`.
    pub fn then_after(&self, inner: &Affine) -> Affine {
        let mut m = [[0.0; 3]; 3];
        for (r, row) in m.iter_mut().enumerate() {
            for (c, x) in row.iter_mut().enumerate() {
                *x = (0..3).map(|k| self.m[r][k] * inner.m[k][c]).sum();
            }
        }
        Affine { m, t: self.point(inner.t) }
    }

    pub fn point(&self, p: P3) -> P3 {
        let mut out = self.t;
        for (r, o) in out.iter_mut().enumerate() {
            *o += (0..3).map(|k| self.m[r][k] * p[k]).sum::<f64>();
        }
        out
    }

    fn vector(&self, v: P3) -> P3 {
        let mut out = [0.0; 3];
        for (r, o) in out.iter_mut().enumerate() {
            *o = (0..3).map(|k| self.m[r][k] * v[k]).sum();
        }
        out
    }

    fn det(&self) -> f64 {
        let m = &self.m;
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }

    /// The uniform scale (lengths, radii).
    // Standalone crate, so cad_geom::det is out of reach; det::cbrt is this same call today.
    #[allow(clippy::disallowed_methods)]
    fn scale(&self) -> f64 {
        self.det().abs().cbrt()
    }
}

fn unit(v: P3) -> Option<P3> {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (l.is_finite() && l > 1e-300).then(|| [v[0] / l, v[1] / l, v[2] / l])
}

/// A STEP real: always with a decimal point (or an exponent), never non-finite.
pub fn r(x: f64) -> String {
    let x = if x.is_finite() { x } else { 0.0 };
    let s = format!("{x:?}");
    if s.contains('.') || s.contains('e') || s.contains('E') { s.replace('e', "E") } else { format!("{s}.") }
}

/// A STEP string's contents: quotes doubled, backslashes escaped, anything outside printable
/// ASCII as `\X2\hhhh\X0\` (UTF-16, as ISO 10303-21 writes it).
pub fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut wide: Vec<u16> = Vec::new();
    let flush = |out: &mut String, wide: &mut Vec<u16>| {
        if !wide.is_empty() {
            out.push_str("\\X2\\");
            for u in wide.iter() {
                let _ = write!(out, "{u:04X}");
            }
            out.push_str("\\X0\\");
            wide.clear();
        }
    };
    for c in s.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut out, &mut wide);
            match c {
                '\'' => out.push_str("''"),
                '\\' => out.push_str("\\\\"),
                _ => out.push(c),
            }
        } else if !c.is_control() {
            let mut buf = [0u16; 2];
            wide.extend_from_slice(c.encode_utf16(&mut buf));
        }
    }
    flush(&mut out, &mut wide);
    out
}

/// The DATA section being written: entity lines, numbered from 1.
#[derive(Default)]
pub struct Out {
    pub lines: Vec<String>,
}

impl Out {
    pub fn add(&mut self, line: impl Into<String>) -> u64 {
        self.lines.push(line.into());
        self.lines.len() as u64
    }

    pub fn point(&mut self, p: P3) -> u64 {
        self.add(format!("CARTESIAN_POINT('',({},{},{}))", r(p[0]), r(p[1]), r(p[2])))
    }

    pub fn direction(&mut self, d: P3) -> u64 {
        self.add(format!("DIRECTION('',({},{},{}))", r(d[0]), r(d[1]), r(d[2])))
    }

    /// An `AXIS2_PLACEMENT_3D` at `o` with `z` and a reference `x` (made square to `z`).
    pub fn placement(&mut self, o: P3, z: P3, x: P3) -> u64 {
        let z = unit(z).unwrap_or([0.0, 0.0, 1.0]);
        let d = x[0] * z[0] + x[1] * z[1] + x[2] * z[2];
        let x = unit([x[0] - d * z[0], x[1] - d * z[1], x[2] - d * z[2]]).unwrap_or_else(|| perp(z));
        let p = self.point(o);
        let zd = self.direction(z);
        let xd = self.direction(x);
        self.add(format!("AXIS2_PLACEMENT_3D('',#{p},#{zd},#{xd})"))
    }

    /// The header, the entities and the end, as a STEP file.
    pub fn finish(&self, system: &str, description: &str) -> String {
        let mut s = format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('{}'),'2;1');\nFILE_NAME('','',(''),(''),'PureCAD f3d','{}','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n",
            text(description),
            text(system)
        );
        for (i, l) in self.lines.iter().enumerate() {
            let _ = writeln!(s, "#{}={l};", i + 1);
        }
        s.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        s
    }
}

/// Any direction square to `z`.
fn perp(z: P3) -> P3 {
    let a = if z[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let d = a[0] * z[0] + a[1] * z[1] + a[2] * z[2];
    unit([a[0] - d * z[0], a[1] - d * z[1], a[2] - d * z[2]]).unwrap_or([1.0, 0.0, 0.0])
}

/// The representation context in millimetres and radians; its id.
pub fn context(o: &mut Out, tolerance: f64) -> u64 {
    let mm = o.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let rad = o.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let sr = o.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
    let unc = o.add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{mm},'distance_accuracy_value','')", r(tolerance)));
    o.add(format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr}))REPRESENTATION_CONTEXT('',''))"
    ))
}

fn ids(list: &[u64]) -> String {
    let mut s = String::new();
    for (i, id) in list.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "#{id}");
    }
    s
}

fn reals(list: impl IntoIterator<Item = f64>) -> String {
    list.into_iter().map(r).collect::<Vec<_>>().join(",")
}

fn ints(list: &[usize]) -> String {
    list.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(",")
}

/// One body written: the solid items (or surface models), and what was left out.
pub struct Written {
    pub items: Vec<u64>,
    pub warnings: Vec<String>,
}

/// Writes `body`, placed by `at`, as STEP solids (closed shells) and surface models (open
/// shells), named `name`.
pub fn body(o: &mut Out, body: &Body, at: &Affine, name: &str) -> Written {
    let mut w =
        Writer { o, at: *at, s: at.scale(), warnings: Vec::new(), curves: vec![None; body.curves.len()], surfaces: vec![None; body.surfaces.len()] };
    if at.det() < 0.0 {
        w.warnings.push(format!("{name}: placed mirrored; its faces may come in turned inside out"));
    }
    let mut vertices: Vec<Option<u64>> = vec![None; body.vertices.len()];
    let mut edges: Vec<Option<Option<u64>>> = vec![None; body.edges.len()];
    let mut faces: Vec<Option<u64>> = vec![None; body.faces.len()];
    let mut left_out = 0usize;
    for (fi, face) in body.faces.iter().enumerate() {
        let Some(surface) = w.surface_of(body, face.surface) else {
            left_out += 1;
            continue;
        };
        let mut bounds = Vec::new();
        let mut complete = true;
        for lp in &face.loops {
            let mut oes = Vec::new();
            for ce in lp {
                let edge = match edges.get(ce.edge).copied().flatten() {
                    Some(e) => e,
                    None => {
                        let e = w.edge(body, ce.edge, &mut vertices);
                        if let Some(slot) = edges.get_mut(ce.edge) {
                            *slot = Some(e);
                        }
                        e
                    }
                };
                let Some(edge) = edge else {
                    complete = false;
                    break;
                };
                oes.push(w.o.add(format!("ORIENTED_EDGE('',*,*,#{edge},{})", if ce.forward { ".T." } else { ".F." })));
            }
            if !complete {
                break;
            }
            if oes.is_empty() {
                continue;
            }
            let lp = w.o.add(format!("EDGE_LOOP('',({}))", ids(&oes)));
            bounds.push(w.o.add(format!("FACE_BOUND('',#{lp},.T.)")));
        }
        for &v in &face.point_loops {
            if let Some(vp) = w.vertex(body, v, &mut vertices) {
                let lp = w.o.add(format!("VERTEX_LOOP('',#{vp})"));
                bounds.push(w.o.add(format!("FACE_BOUND('',#{lp},.T.)")));
            }
        }
        if !complete || bounds.is_empty() {
            left_out += 1;
            continue;
        }
        let sense = if face.reversed { ".F." } else { ".T." };
        if let Some(slot) = faces.get_mut(fi) {
            *slot = Some(w.o.add(format!("ADVANCED_FACE('',({}),#{surface},{sense})", ids(&bounds))));
        }
    }
    if left_out > 0 {
        w.warnings.push(format!("{name}: {left_out} face(s) could not be written and were left out"));
    }
    let mut items = Vec::new();
    let label = text(name);
    for lump in &body.lumps {
        let mut solid_shells = Vec::new();
        let mut open = Vec::new();
        for shell in &lump.shells {
            let list: Vec<u64> = shell.faces.iter().filter_map(|&f| faces.get(f).copied().flatten()).collect();
            if list.is_empty() {
                continue;
            }
            let closed = list.len() == shell.faces.len() && body.shell_is_closed(shell);
            if closed {
                solid_shells.push(w.o.add(format!("CLOSED_SHELL('',({}))", ids(&list))));
            } else {
                open.push(w.o.add(format!("OPEN_SHELL('',({}))", ids(&list))));
            }
        }
        if let Some((&outer, voids)) = solid_shells.split_first() {
            if voids.is_empty() {
                items.push(w.o.add(format!("MANIFOLD_SOLID_BREP('{label}',#{outer})")));
            } else {
                let voids: Vec<u64> = voids.iter().map(|&v| w.o.add(format!("ORIENTED_CLOSED_SHELL('',*,#{v},.F.)"))).collect();
                items.push(w.o.add(format!("BREP_WITH_VOIDS('{label}',#{outer},({}))", ids(&voids))));
            }
        }
        if !open.is_empty() {
            items.push(w.o.add(format!("SHELL_BASED_SURFACE_MODEL('{label}',({}))", ids(&open))));
        }
    }
    Written { items, warnings: w.warnings }
}

struct Writer<'a> {
    o: &'a mut Out,
    at: Affine,
    s: f64,
    warnings: Vec<String>,
    curves: Vec<Option<Option<u64>>>,
    surfaces: Vec<Option<Option<u64>>>,
}

impl Writer<'_> {
    fn vertex(&mut self, body: &Body, v: usize, done: &mut [Option<u64>]) -> Option<u64> {
        if let Some(id) = done.get(v).copied().flatten() {
            return Some(id);
        }
        let p = body.vertices.get(v)?.point;
        let c = self.o.point(self.at.point(p));
        let id = self.o.add(format!("VERTEX_POINT('',#{c})"));
        if let Some(slot) = done.get_mut(v) {
            *slot = Some(id);
        }
        Some(id)
    }

    fn edge(&mut self, body: &Body, e: usize, vertices: &mut [Option<u64>]) -> Option<u64> {
        let edge = body.edges.get(e)?;
        let curve = self.curve_of(body, edge.curve)?;
        let a = self.vertex(body, edge.vertices[0], vertices)?;
        let b = self.vertex(body, edge.vertices[1], vertices)?;
        let sense = if edge.t[1] >= edge.t[0] { ".T." } else { ".F." };
        Some(self.o.add(format!("EDGE_CURVE('',#{a},#{b},#{curve},{sense})")))
    }

    fn curve_of(&mut self, body: &Body, c: usize) -> Option<u64> {
        if let Some(done) = self.curves.get(c).copied().flatten() {
            return done;
        }
        let id = match body.curves.get(c) {
            Some(curve) => self.curve(curve),
            None => None,
        };
        if let Some(slot) = self.curves.get_mut(c) {
            *slot = Some(id);
        }
        id
    }

    fn surface_of(&mut self, body: &Body, s: usize) -> Option<u64> {
        if let Some(done) = self.surfaces.get(s).copied().flatten() {
            return done;
        }
        let id = match body.surfaces.get(s) {
            Some(surface) => self.surface(surface),
            None => None,
        };
        if let Some(slot) = self.surfaces.get_mut(s) {
            *slot = Some(id);
        }
        id
    }

    fn curve(&mut self, c: &Curve) -> Option<u64> {
        match c {
            Curve::Line { origin, dir } => {
                let p = self.o.point(self.at.point(*origin));
                let d = unit(self.at.vector(*dir))?;
                let dd = self.o.direction(d);
                // Lines are parameterised by arc length.
                let v = self.o.add(format!("VECTOR('',#{dd},1.)"));
                Some(self.o.add(format!("LINE('',#{p},#{v})")))
            }
            Curve::Ellipse { center, normal, major_dir, major, minor } => {
                let ax = self.o.placement(self.at.point(*center), self.at.vector(*normal), self.at.vector(*major_dir));
                if (major - minor).abs() <= 1e-12 * major.abs() {
                    Some(self.o.add(format!("CIRCLE('',#{ax},{})", r(major * self.s))))
                } else {
                    Some(self.o.add(format!("ELLIPSE('',#{ax},{},{})", r(major * self.s), r(minor * self.s))))
                }
            }
            Curve::BSpline(b) => self.bspline_curve(b),
            Curve::Interpolated { params, points } => self.polyline(params, points),
            Curve::Helix(h) => self.bspline_curve(&h.bspline(h.spans.max(4))),
            Curve::OnSurface { surface, pcurve } => {
                // A curve on a surface known by its parameter curve: points on the surface (its
                // stored approximation, for a blend) along the parameter curve.
                let target = match surface.as_ref() {
                    Surface::RollingBall { stored: Some(s), .. } => s.as_ref(),
                    s => s,
                };
                let Surface::BSpline(sb) = target else {
                    self.warnings.push("a curve on a surface that is not a B-spline was left out".into());
                    return None;
                };
                let (t0, t1) = range_2d(pcurve)?;
                let n = (pcurve.poles.len() * 8).clamp(16, 512);
                let params: Vec<f64> = (0..=n).map(|i| t0 + (t1 - t0) * i as f64 / n as f64).collect();
                let points: Vec<P3> = params.iter().filter_map(|&t| eval_2d(pcurve, t)).map(|[u, v]| sb.eval(u, v)).collect();
                if points.len() != params.len() || points.iter().flatten().any(|x| !x.is_finite()) {
                    self.warnings.push("a curve on a blend could not be evaluated and was left out".into());
                    return None;
                }
                self.polyline(&params, &points)
            }
            Curve::Unknown(why) => {
                self.warnings.push(format!("an edge the file's reader could not decode was left out ({why})"));
                None
            }
        }
    }

    /// A degree-1 B-spline through `points` at `params` (strictly increasing).
    fn polyline(&mut self, params: &[f64], points: &[P3]) -> Option<u64> {
        if params.len() < 2 || params.len() != points.len() || params.windows(2).any(|w| w[1] <= w[0]) {
            self.warnings.push("a curve known by points could not be written and was left out".into());
            return None;
        }
        let pts: Vec<u64> = points.iter().map(|p| self.o.point(self.at.point(*p))).collect();
        let mut mults = vec![1usize; params.len()];
        if let Some(m) = mults.first_mut() {
            *m = 2;
        }
        if let Some(m) = mults.last_mut() {
            *m = 2;
        }
        Some(self.o.add(format!(
            "B_SPLINE_CURVE_WITH_KNOTS('',1,({}),.UNSPECIFIED.,.U.,.U.,({}),({}),.UNSPECIFIED.)",
            ids(&pts),
            ints(&mults),
            reals(params.iter().copied())
        )))
    }

    fn bspline_curve(&mut self, b: &BSplineCurve) -> Option<u64> {
        if b.mults.iter().sum::<usize>() != b.poles.len() + b.degree + 1 || b.knots.len() != b.mults.len() {
            self.warnings.push("a B-spline curve with inconsistent knots was left out".into());
            return None;
        }
        let pts: Vec<u64> = b.poles.iter().map(|p| self.o.point(self.at.point(*p))).collect();
        let (ms, ks) = (ints(&b.mults), reals(b.knots.iter().copied()));
        match &b.weights {
            Some(wts) if wts.len() == b.poles.len() => Some(self.o.add(format!(
                "(BOUNDED_CURVE()B_SPLINE_CURVE({},({}),.UNSPECIFIED.,.U.,.U.)B_SPLINE_CURVE_WITH_KNOTS(({ms}),({ks}),.UNSPECIFIED.)CURVE()GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE(({}))REPRESENTATION_ITEM(''))",
                b.degree,
                ids(&pts),
                reals(wts.iter().copied())
            ))),
            _ => Some(self.o.add(format!("B_SPLINE_CURVE_WITH_KNOTS('',{},({}),.UNSPECIFIED.,.U.,.U.,({ms}),({ks}),.UNSPECIFIED.)", b.degree, ids(&pts)))),
        }
    }

    fn bspline_surface(&mut self, b: &BSplineSurface) -> Option<u64> {
        let ok = b.u_mults.iter().sum::<usize>() == b.nu + b.u_degree + 1
            && b.v_mults.iter().sum::<usize>() == b.nv + b.v_degree + 1
            && b.poles.len() == b.nu * b.nv
            && b.u_knots.len() == b.u_mults.len()
            && b.v_knots.len() == b.v_mults.len();
        if !ok {
            self.warnings.push("a B-spline surface with inconsistent knots was left out".into());
            return None;
        }
        let mut rows = Vec::with_capacity(b.nu);
        for iu in 0..b.nu {
            let row: Vec<u64> = (0..b.nv).filter_map(|iv| b.poles.get(iu * b.nv + iv)).map(|p| self.o.point(self.at.point(*p))).collect();
            rows.push(format!("({})", ids(&row)));
        }
        let rows = rows.join(",");
        let (um, vm, uk, vk) = (ints(&b.u_mults), ints(&b.v_mults), reals(b.u_knots.iter().copied()), reals(b.v_knots.iter().copied()));
        match &b.weights {
            Some(wts) if wts.len() == b.poles.len() => {
                let wrows: Vec<String> =
                    (0..b.nu).map(|iu| format!("({})", reals((0..b.nv).filter_map(|iv| wts.get(iu * b.nv + iv).copied())))).collect();
                Some(self.o.add(format!(
                    "(BOUNDED_SURFACE()B_SPLINE_SURFACE({},{},({rows}),.UNSPECIFIED.,.U.,.U.,.U.)B_SPLINE_SURFACE_WITH_KNOTS(({um}),({vm}),({uk}),({vk}),.UNSPECIFIED.)GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(({}))REPRESENTATION_ITEM('')SURFACE())",
                    b.u_degree,
                    b.v_degree,
                    wrows.join(",")
                )))
            }
            _ => Some(self.o.add(format!(
                "B_SPLINE_SURFACE_WITH_KNOTS('',{},{},({rows}),.UNSPECIFIED.,.U.,.U.,.U.,({um}),({vm}),({uk}),({vk}),.UNSPECIFIED.)",
                b.u_degree, b.v_degree
            ))),
        }
    }

    fn surface(&mut self, s: &Surface) -> Option<u64> {
        let s_len = self.s;
        match s {
            Surface::Plane { origin, normal, u_dir } => {
                let ax = self.o.placement(self.at.point(*origin), self.at.vector(*normal), self.at.vector(*u_dir));
                Some(self.o.add(format!("PLANE('',#{ax})")))
            }
            Surface::Cone { origin, axis, ref_dir, radius, half_angle } => {
                let (z, angle) = if *half_angle < 0.0 {
                    (self.at.vector([-axis[0], -axis[1], -axis[2]]), -half_angle)
                } else {
                    (self.at.vector(*axis), *half_angle)
                };
                let ax = self.o.placement(self.at.point(*origin), z, self.at.vector(*ref_dir));
                if angle.abs() < 1e-12 {
                    Some(self.o.add(format!("CYLINDRICAL_SURFACE('',#{ax},{})", r(radius * s_len))))
                } else {
                    Some(self.o.add(format!("CONICAL_SURFACE('',#{ax},{},{})", r(radius * s_len), r(angle))))
                }
            }
            Surface::Sphere { center, axis, ref_dir, radius } => {
                let ax = self.o.placement(self.at.point(*center), self.at.vector(*axis), self.at.vector(*ref_dir));
                Some(self.o.add(format!("SPHERICAL_SURFACE('',#{ax},{})", r(radius * s_len))))
            }
            Surface::Torus { center, axis, ref_dir, major, minor } => {
                let ax = self.o.placement(self.at.point(*center), self.at.vector(*axis), self.at.vector(*ref_dir));
                Some(self.o.add(format!("TOROIDAL_SURFACE('',#{ax},{},{})", r(major * s_len), r(minor * s_len))))
            }
            Surface::BSpline(b) => self.bspline_surface(b),
            Surface::Extrusion { curve, dir } => {
                let c = self.curve(curve)?;
                let d = self.at.vector(*dir);
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let dd = self.o.direction(unit(d)?);
                let v = self.o.add(format!("VECTOR('',#{dd},{})", r(len)));
                Some(self.o.add(format!("SURFACE_OF_LINEAR_EXTRUSION('',#{c},#{v})")))
            }
            Surface::Revolution { curve, origin, axis } => {
                let c = self.curve(curve)?;
                let p = self.o.point(self.at.point(*origin));
                let d = self.o.direction(unit(self.at.vector(*axis))?);
                let ax = self.o.add(format!("AXIS1_PLACEMENT('',#{p},#{d})"));
                Some(self.o.add(format!("SURFACE_OF_REVOLUTION('',#{c},#{ax})")))
            }
            Surface::Offset { basis, distance } => {
                let b = self.surface(basis)?;
                Some(self.o.add(format!("OFFSET_SURFACE('',#{b},{},.F.)", r(distance * s_len))))
            }
            Surface::RollingBall { stored: Some(stored), .. } => self.surface(stored),
            Surface::RollingBall { stored: None, .. } => {
                self.warnings.push("a fillet (rolling-ball blend) saved without its surface could not be built yet".into());
                None
            }
            Surface::Ruled { .. } | Surface::ArcSweep { .. } => {
                self.warnings.push("a thread flank or root (ruled or swept surface) could not be written yet".into());
                None
            }
            Surface::Unknown(why) => {
                self.warnings.push(format!("a face the file's reader could not decode was left out ({why})"));
                None
            }
        }
    }
}

/// The parameter range of a 2D B-spline.
fn range_2d(b: &BSplineCurve2d) -> Option<(f64, f64)> {
    let t0 = *b.knots.first()?;
    let t1 = *b.knots.last()?;
    (t1 > t0).then_some((t0, t1))
}

/// A 2D (possibly rational) B-spline at `t`, by de Boor's algorithm.
fn eval_2d(b: &BSplineCurve2d, t: f64) -> Option<[f64; 2]> {
    let p = b.degree;
    let mut flat = Vec::new();
    for (k, m) in b.knots.iter().zip(&b.mults) {
        for _ in 0..*m {
            flat.push(*k);
        }
    }
    let n = b.poles.len();
    if n == 0 || flat.len() != n + p + 1 {
        return None;
    }
    let lo = *flat.get(p)?;
    let hi = *flat.get(n)?;
    let t = t.clamp(lo, hi);
    let mut span = p;
    while span + 1 < n && flat.get(span + 1).is_some_and(|&k| t >= k) {
        span += 1;
    }
    let w = |i: usize| b.weights.as_ref().and_then(|w| w.get(i).copied()).unwrap_or(1.0);
    let mut d: Vec<[f64; 3]> = (0..=p)
        .map(|j| {
            let i = span + j - p;
            let q = b.poles.get(i).copied().unwrap_or([0.0, 0.0]);
            let wi = w(i);
            [q[0] * wi, q[1] * wi, wi]
        })
        .collect();
    for rr in 1..=p {
        for j in (rr..=p).rev() {
            let i = span + j - p;
            let a0 = *flat.get(i)?;
            let a1 = *flat.get(i + p + 1 - rr)?;
            let den = a1 - a0;
            let alpha = if den.abs() < 1e-300 { 0.0 } else { (t - a0) / den };
            let (prev, cur) = (*d.get(j - 1)?, *d.get(j)?);
            if let Some(x) = d.get_mut(j) {
                *x = [(1.0 - alpha) * prev[0] + alpha * cur[0], (1.0 - alpha) * prev[1] + alpha * cur[1], (1.0 - alpha) * prev[2] + alpha * cur[2]];
            }
        }
    }
    let h = *d.get(p)?;
    (h[2].abs() > 1e-300).then(|| [h[0] / h[2], h[1] / h[2]])
}
