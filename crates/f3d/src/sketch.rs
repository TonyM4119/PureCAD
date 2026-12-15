//! A Fusion design's sketches: each one's plane and its lines, arcs and circles, in millimetres,
//! as the design's timeline holds them (Mitcad's decoding of the design streams).
//!
//! The curves are Fusion's stored geometry. Its constraints and dimensions come with the
//! points and curves they hold ([`Constraint`]); the caller keeps those its sketches can hold
//! without moving the geometry. A curve of another kind (a spline, an ellipse, a conic) is left
//! out and named in the sketch's `left_out`.

use std::collections::{BTreeMap, HashMap};

use mitcad_f3d::design::ir::{Detail, Dump, RefValue, SketchCurve, SketchDetail};

/// Millimetres in one of the file's units (cm).
const MM: f64 = 10.0;

/// A sketch of the design.
#[derive(Clone, Debug, PartialEq)]
pub struct Sketch {
    pub name: String,
    /// Its place in the design's timeline, which an extrusion's profile names it by.
    pub index: Option<i64>,
    /// The sketch plane in model space (mm): its origin and its unit x and y axes.
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub curves: Vec<Curve>,
    /// Its constraints and driving dimensions, in the file's order.
    pub constraints: Vec<Constraint>,
    /// The curves not read, by kind (`SketchFittedSpline`, ...).
    pub left_out: Vec<String>,
    /// It is drawn on a planar face of a body.
    pub on_face: bool,
    /// A point on that face (mm), where the file gives one.
    pub face_point: Option<[f64; 3]>,
}

/// A constraint or a driving dimension of a sketch, as Fusion names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Constraint {
    /// `HorizontalConstraint`, `SketchLinearDimension`, ... (`UntypedDimension`: a dimension the
    /// decoding gives no type, such as a line's length).
    pub kind: String,
    pub entities: Vec<Entity>,
    /// A linear dimension's `HorizontalDimensionOrientation`, `VerticalDimensionOrientation` or
    /// `AlignedDimensionOrientation`.
    pub orientation: Option<String>,
    /// False for a dimension Fusion only shows (driven); constraints are always true.
    pub driving: bool,
    /// A dimension's expression as typed in Fusion (`width / 2`, `12 in`), where the file has it.
    pub expression: Option<String>,
}

/// What a constraint holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entity {
    /// A sketch point, at its place (sketch coordinates, mm).
    Point([f64; 2]),
    /// One of the sketch's `curves`, by index.
    Curve(usize),
    /// Something not read: a curve left out, or an entity outside the sketch.
    Other,
}

/// A curve of a sketch, in sketch coordinates (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub shape: Shape,
    /// Construction or centre line.
    pub construction: bool,
    /// Projected (or linked) from the model or another sketch.
    pub reference: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Line {
        a: [f64; 2],
        b: [f64; 2],
    },
    /// Counter-clockwise about the sketch normal from `a` to `b`, round `c`.
    Arc {
        c: [f64; 2],
        a: [f64; 2],
        b: [f64; 2],
    },
    Circle {
        c: [f64; 2],
        r: f64,
    },
}

/// The sketches of the design, in timeline order, leaving out those rolled back or suppressed.
pub fn sketches(dump: &Dump) -> Vec<Sketch> {
    let items = dump.timeline.as_ref().and_then(|t| t.items.as_deref()).unwrap_or(&[]);
    items
        .iter()
        .filter(|item| item.is_rolled_back != Some(true) && item.is_suppressed != Some(true))
        .filter_map(|item| match &item.detail {
            Some(Detail::Sketch(detail)) => {
                let name = item.name.clone().flatten().or_else(|| detail.name.clone().flatten()).unwrap_or_else(|| "Sketch".into());
                sketch(detail, name, item.index)
            }
            _ => None,
        })
        .collect()
}

fn sketch(d: &SketchDetail, name: String, timeline_index: Option<i64>) -> Option<Sketch> {
    if d.is_3d == Some(true) {
        return None;
    }
    let frame = d.model_frame.as_ref()?;
    let (origin, x, y) = (frame.origin?, frame.x_axis?, frame.y_axis?);
    let points: std::collections::HashMap<&str, [f64; 3]> =
        d.points.as_deref().unwrap_or(&[]).iter().filter_map(|p| Some((p.id.as_deref()?, p.xyz?))).collect();
    let at = |id: &Option<Option<String>>| id.as_ref().and_then(Option::as_deref).and_then(|id| points.get(id)).map(|p| flat(*p));
    let mut curves = Vec::new();
    let mut left_out = Vec::new();
    // Fusion's curve ids, to the index of the curve read.
    let mut index: HashMap<&str, usize> = HashMap::new();
    for c in d.curves.as_deref().unwrap_or(&[]) {
        match curve(c, &at) {
            Some(shape) => curves.push({
                if let Some(id) = c.id.as_deref() {
                    index.insert(id, curves.len());
                }
                Curve {
                    shape,
                    // A projected curve makes profiles as a drawn one does, as in Fusion.
                    construction: c.is_construction == Some(true) || c.is_center_line == Some(true),
                    reference: c.is_reference == Some(true) || c.is_linked == Some(true),
                }
            }),
            None => left_out.push(c.curve_type.clone().unwrap_or_else(|| "a curve of an unknown kind".into())),
        }
    }
    let entity = |r: &RefValue| match r {
        RefValue::Id(id) => points
            .get(id.as_str())
            .map(|p| Entity::Point(flat(*p)))
            .or_else(|| index.get(id.as_str()).map(|i| Entity::Curve(*i)))
            .unwrap_or(Entity::Other),
        _ => Entity::Other,
    };
    let entities = |refs: &Option<BTreeMap<String, RefValue>>| -> Vec<Entity> {
        match refs.as_ref().and_then(|r| r.get("entities")) {
            Some(RefValue::List(items)) => items.iter().map(entity).collect(),
            Some(one) => vec![entity(one)],
            None => Vec::new(),
        }
    };
    let mut constraints: Vec<Constraint> = d
        .constraints
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter_map(|k| {
            Some(Constraint { kind: k.constraint_type.clone()?, entities: entities(&k.refs), orientation: None, driving: true, expression: None })
        })
        .collect();
    constraints.extend(d.dimensions.as_deref().unwrap_or(&[]).iter().map(|k| {
        Constraint {
            // A linear dimension on one line (its length) has no type in the decoding: it is
            // named here by what it holds, and the caller reads it by its entities.
            kind: k.dimension_type.clone().unwrap_or_else(|| "UntypedDimension".into()),
            entities: entities(&k.refs),
            orientation: k.props.as_ref().and_then(|p| p.get("orientation")).and_then(|o| o.as_str()).map(str::to_string),
            driving: k.is_driving != Some(false),
            expression: k.parameter.clone().flatten().and_then(|r| match r {
                mitcad_f3d::design::ir::Reference::Parameter(p) => p.expression,
                _ => None,
            }),
        }
    }));
    let face = match d.reference_plane.as_ref() {
        Some(mitcad_f3d::design::ir::Reference::Face(f)) => Some(f.point_on_face.or(f.point).map(scaled)),
        _ => None,
    };
    Some(upright(Sketch {
        name,
        index: timeline_index,
        origin: scaled(origin),
        x: unit(x)?,
        y: unit(y)?,
        curves,
        constraints,
        left_out,
        on_face: face.is_some(),
        face_point: face.flatten(),
    }))
}

/// The sketch turned half a turn in its plane when its y axis points down: Fusion can put a
/// sketch on a face with its axes the other way round (x along world -X, y along world -Y on a
/// top face), and editing it then turned the view upside down. Up is world +Y on a level plane
/// and world +Z on any other. Half a turn keeps the sketch's handedness, so arcs keep their way
/// round and horizontal and vertical stay so; only the coordinates change sign.
fn upright(mut sk: Sketch) -> Sketch {
    let n = [sk.x[1] * sk.y[2] - sk.x[2] * sk.y[1], sk.x[2] * sk.y[0] - sk.x[0] * sk.y[2], sk.x[0] * sk.y[1] - sk.x[1] * sk.y[0]];
    let up = if n[2].abs() > 0.7 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    if sk.y[0] * up[0] + sk.y[1] * up[1] + sk.y[2] * up[2] >= -1e-9 {
        return sk;
    }
    let turn = |p: &mut [f64; 2]| *p = [-p[0], -p[1]];
    sk.x = sk.x.map(|v| -v);
    sk.y = sk.y.map(|v| -v);
    for c in &mut sk.curves {
        match &mut c.shape {
            Shape::Line { a, b } => {
                turn(a);
                turn(b);
            }
            Shape::Circle { c, .. } => turn(c),
            Shape::Arc { c, a, b } => {
                turn(c);
                turn(a);
                turn(b);
            }
        }
    }
    for k in &mut sk.constraints {
        for e in &mut k.entities {
            if let Entity::Point(p) = e {
                turn(p);
            }
        }
    }
    sk
}

fn curve(c: &SketchCurve, at: &dyn Fn(&Option<Option<String>>) -> Option<[f64; 2]>) -> Option<Shape> {
    let g = c.geometry.as_ref();
    let kind = c.curve_type.as_deref().unwrap_or("");
    match kind {
        "SketchLine" => {
            let a = at(&c.start_sketch_point).or_else(|| g?.start_point.map(flat))?;
            let b = at(&c.end_sketch_point).or_else(|| g?.end_point.map(flat))?;
            Some(Shape::Line { a, b })
        }
        "SketchCircle" => {
            let centre = at(&c.center_sketch_point).or_else(|| g?.center.map(flat))?;
            let r = c.radius.or_else(|| g?.radius)? * MM;
            (r > 0.0 && r.is_finite()).then_some(Shape::Circle { c: centre, r })
        }
        "SketchArc" => {
            let centre = at(&c.center_sketch_point).or_else(|| g?.center.map(flat))?;
            let a = at(&c.start_sketch_point).or_else(|| g?.start_point.map(flat))?;
            let b = at(&c.end_sketch_point).or_else(|| g?.end_point.map(flat))?;
            // An arc whose normal points down the sketch normal runs clockwise.
            let clockwise = g.and_then(|g| g.normal).is_some_and(|n| n[2] < 0.0);
            Some(if clockwise { Shape::Arc { c: centre, a: b, b: a } } else { Shape::Arc { c: centre, a, b } })
        }
        _ => None,
    }
}

/// A sketch-space point (cm) in sketch coordinates (mm), dropping its zero z.
/// The line `id` of the sketch at timeline place `index`, its two ends in model space (mm):
/// where a revolve's axis is a sketch line.
pub fn line_in_model(dump: &Dump, index: i64, id: &str) -> Option<([f64; 3], [f64; 3])> {
    let items = dump.timeline.as_ref()?.items.as_deref()?;
    let d = items.iter().find(|i| i.index == Some(index)).and_then(|i| match &i.detail {
        Some(Detail::Sketch(d)) => Some(d),
        _ => None,
    })?;
    let frame = d.model_frame.as_ref()?;
    let (origin, x, y) = (scaled(frame.origin?), unit(frame.x_axis?)?, unit(frame.y_axis?)?);
    let points: HashMap<&str, [f64; 3]> = d.points.as_deref().unwrap_or(&[]).iter().filter_map(|p| Some((p.id.as_deref()?, p.xyz?))).collect();
    let at = |id: &Option<Option<String>>| id.as_ref().and_then(Option::as_deref).and_then(|id| points.get(id)).map(|p| flat(*p));
    let c = d.curves.as_deref()?.iter().find(|c| c.id.as_deref() == Some(id))?;
    let Shape::Line { a, b } = curve(c, &at)? else { return None };
    let world = |p: [f64; 2]| [0, 1, 2].map(|k| origin[k] + x[k] * p[0] + y[k] * p[1]);
    Some((world(a), world(b)))
}

fn flat(p: [f64; 3]) -> [f64; 2] {
    [p[0] * MM, p[1] * MM]
}

fn scaled(p: [f64; 3]) -> [f64; 3] {
    [p[0] * MM, p[1] * MM, p[2] * MM]
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (len > 1e-12 && len.is_finite()).then(|| [v[0] / len, v[1] / len, v[2] / len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sketch_points_are_millimetres_without_their_z() {
        assert_eq!(flat([1.5, -2.0, 0.0]), [15.0, -20.0]);
        assert_eq!(scaled([0.0, 1.0, 2.5]), [0.0, 10.0, 25.0]);
        assert_eq!(unit([0.0, 3.0, 4.0]), Some([0.0, 0.6, 0.8]));
        assert_eq!(unit([0.0, 0.0, 0.0]), None);
    }

    #[test]
    fn a_sketch_with_its_y_axis_down_is_turned_half_a_turn() {
        let sketch = |x: [f64; 3], y: [f64; 3]| Sketch {
            name: "S".into(),
            index: None,
            origin: [0.0; 3],
            on_face: false,
            face_point: None,
            x,
            y,
            curves: vec![Curve { shape: Shape::Line { a: [1.0, 2.0], b: [3.0, 4.0] }, construction: false, reference: false }],
            constraints: vec![Constraint {
                kind: "Coincident".into(),
                entities: vec![Entity::Point([1.0, 2.0])],
                orientation: None,
                driving: true,
                expression: None,
            }],
            left_out: Vec::new(),
        };
        // On a top face with x along -X and y along -Y: turned, the same points in the model.
        let turned = upright(sketch([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]));
        assert_eq!((turned.x, turned.y), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        assert_eq!(turned.curves[0].shape, Shape::Line { a: [-1.0, -2.0], b: [-3.0, -4.0] });
        assert_eq!(turned.constraints[0].entities[0], Entity::Point([-1.0, -2.0]));
        // Already upright, and a wall with its y up: unchanged.
        assert_eq!(upright(sketch([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])).x, [1.0, 0.0, 0.0]);
        assert_eq!(upright(sketch([1.0, 0.0, 0.0], [0.0, 0.0, 1.0])).y, [0.0, 0.0, 1.0]);
    }
}
