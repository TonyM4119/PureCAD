// SPDX-License-Identifier: MIT OR Apache-2.0
//! PureCAD: Fusion 360 designs (`.f3d`) read natively, through Mitcad's MIT `.f3d` reader
//! (`vendor/mitcad`), and restated as STEP for PureCAD's own STEP reader.
//!
//! Phase 1 brings the design's final bodies in, exactly (B-rep, not meshes), in the components
//! the design places them in, with the bodies', components' and occurrences' names. The
//! timeline is not replayed yet: the import is the design as it was saved.
//!
//! Mitcad reads the file from its contents alone (black-box study of files; no Autodesk code).
//! Nothing here keeps or sends anything: the bytes in, STEP text and warnings out.

use std::collections::{BTreeMap, HashMap};

use mitcad_f3d::F3dFile;
use mitcad_f3d::convert::{ConvertedBody, Options};
use mitcad_f3d::design::ir::{Dump, Mat4, OccurrenceNode};

pub mod step;

use step::{Affine, Out};

/// File extensions read here (lower case): Fusion 360 designs.
pub const F3D_EXTS: [&str; 1] = ["f3d"];

/// Whether the file name is a Fusion 360 design (any case).
pub fn is_f3d_path(path: &str) -> bool {
    std::path::Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| F3D_EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// A design restated as STEP.
#[derive(Clone, Debug)]
pub struct Read {
    pub step: String,
    pub warnings: Vec<String>,
}

/// One component's bodies, in the component's own coordinates (mm), with their names.
struct Part {
    name: String,
    bodies: Vec<(String, mitcad_f3d::brep::Body)>,
}

/// Reads a Fusion 360 design and restates its bodies, components and names as STEP.
pub fn read(bytes: &[u8], file: &str) -> Result<Read, String> {
    let label = std::path::Path::new(file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "design.f3d".into());
    let doc = F3dFile::from_bytes(bytes.to_vec()).map_err(|e| format!("{label}: not a Fusion 360 design: {e}"))?;
    let mut warnings = Vec::new();
    let design = match mitcad_f3d::design::decode_streams(&doc, &label) {
        Ok(d) => d.dump,
        Err(e) => {
            warnings.push(format!("the design's structure could not be read ({e}); its bodies are brought in on their own"));
            None
        }
    };
    let options = Options::default();
    let parts = parts(&doc, design.as_ref(), &options, &mut warnings);
    if parts.values().all(|p| p.bodies.is_empty()) {
        let why = warnings.first().cloned().unwrap_or_else(|| "it has no solid or surface bodies".into());
        return Err(format!("{label}: nothing to bring in ({why})"));
    }
    let stem = std::path::Path::new(&label).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Design".into());
    let step = write(&stem, design.as_ref(), &parts, &mut warnings);
    Ok(Read { step, warnings })
}

/// One body blob (`BREP.<guid>.smb`, ASM binary) restated as STEP: its top-level bodies, in the
/// blob's own coordinates. For tests and for blobs taken out of a design.
pub fn blob_to_step(entry: &str, data: &[u8]) -> Result<Read, String> {
    let blob = mitcad_f3d::read_blob(entry, data, &Options::default()).map_err(|e| format!("{entry}: not read: {e}"))?;
    let mut warnings = Vec::new();
    let mut part = Part { name: String::new(), bodies: Vec::new() };
    for (i, b) in blob.bodies.iter().filter(|b| b.top_level).enumerate() {
        let name = format!("Body{}", i + 1);
        warnings.extend(b.issues.iter().take(3).map(|issue| format!("{name}: {issue}")));
        part.bodies.push((name, b.body.clone()));
    }
    let parts = BTreeMap::from([(0, part)]);
    let stem = guid_of(entry).to_string();
    let step = write(&stem, None, &parts, &mut warnings);
    Ok(Read { step, warnings })
}

/// The bodies of each component (by the component's object id; 0 for bodies whose component is
/// not known), read from the file's body blobs.
fn parts(doc: &F3dFile, dump: Option<&Dump>, options: &Options, warnings: &mut Vec<String>) -> BTreeMap<u64, Part> {
    let f3d = dump.and_then(|d| d.f3d.as_ref());
    // Which component each blob GUID belongs to.
    let mut component_of: HashMap<String, u64> = HashMap::new();
    for b in f3d.and_then(|f| f.brep_blobs.as_deref()).unwrap_or(&[]) {
        if let (Some(file), Some(c)) = (b.file.as_deref(), b.component.flatten()) {
            component_of.insert(guid_of(file).to_ascii_lowercase(), c);
        }
    }
    // The bodies' names, by (blob GUID, ASM record).
    let mut names: HashMap<(String, u64), String> = HashMap::new();
    for look in f3d.and_then(|f| f.appearance.as_ref()).and_then(|a| a.bodies.as_deref()).unwrap_or(&[]) {
        if let (Some(blob), Some(record), Some(name)) = (look.blob.as_deref(), look.record, look.name.as_deref()) {
            names.insert((guid_of(blob).to_ascii_lowercase(), record), name.to_string());
        }
    }
    let looks = f3d.and_then(|f| f.appearance.as_ref()).and_then(|a| a.bodies.as_deref()).unwrap_or(&[]);
    warnings.push(format!(
        "f3d: {} named bodies in the design: {}",
        looks.len(),
        looks
            .iter()
            .map(|l| format!(
                "{} ({} @{:?})",
                l.name.as_deref().unwrap_or("?"),
                l.blob.as_deref().map(guid_of).unwrap_or("?").chars().take(8).collect::<String>(),
                l.record
            ))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let component_names: HashMap<u64, String> = dump
        .and_then(|d| d.components.as_deref())
        .unwrap_or(&[])
        .iter()
        .filter_map(|c| Some((c.f3d.as_ref()?.object_id?, c.name.clone().flatten().unwrap_or_default())))
        .collect();
    let root =
        dump.and_then(|d| d.components.as_deref()).unwrap_or(&[]).iter().find(|c| c.is_root == Some(true)).and_then(|c| c.f3d.as_ref()?.object_id);
    let mut out: BTreeMap<u64, Part> = BTreeMap::new();
    // Blobs by GUID: the history blob (whose records the names use) and the plain one.
    let mut blobs: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
    for b in doc.body_blobs() {
        let slot = blobs.entry(b.guid.to_ascii_lowercase()).or_default();
        if b.history {
            slot.0 = Some(b.entry);
        } else {
            slot.1 = Some(b.entry);
        }
    }
    let mut unnamed = 0usize;
    let several = blobs.len() > 1;
    for (guid, (history, plain)) in blobs {
        let named: Vec<(u64, &String)> = names.iter().filter(|((g, _), _)| *g == guid).map(|((_, r), n)| (*r, n)).collect();
        // The final bodies are the plain blob's top-level bodies; the history blob (.smbh) also
        // holds earlier states of them (they came in as extra, open bodies), so it is read only
        // when a component has no plain blob.
        let (entry, from_history) = match (&plain, &history) {
            (Some(p), _) => (p.clone(), false),
            (None, Some(h)) => (h.clone(), true),
            (None, None) => continue,
        };
        let data = match doc.read_large(&entry) {
            Ok(d) => d,
            Err(e) => {
                warnings.push(format!("{entry}: not read: {e}"));
                continue;
            }
        };
        let blob = match mitcad_f3d::read_blob(&entry, &data, options) {
            Ok(b) => b,
            Err(e) => {
                warnings.push(format!("{entry}: not read: {e}"));
                continue;
            }
        };
        if let Some(why) = &blob.truncated {
            warnings.push(format!("{entry}: read only in part ({why})"));
        }
        // A blob no component claims belongs to the root when the design has one component.
        let component = component_of.get(&guid).copied().or(if component_names.len() <= 1 { root } else { None }).unwrap_or(0);
        let part =
            out.entry(component).or_insert_with(|| Part { name: component_names.get(&component).cloned().unwrap_or_default(), bodies: Vec::new() });
        let chosen: Vec<&ConvertedBody> = blob.bodies.iter().filter(|b| b.top_level).collect();
        // The names are by the history blob's records: in record order they are the bodies' order.
        let mut by_order: Vec<(u64, &String)> = named.clone();
        by_order.sort_by_key(|(r, _)| *r);
        let names_fit = by_order.len() == chosen.len();
        // f3d: what each blob held, for a report of a design that came in wrongly. While the
        // reader is new this is written for every design (one line per blob and per body).
        let _ = several;
        for b in &blob.bodies {
            let closed = b.body.lumps.iter().all(|l| l.shells.iter().all(|sh| b.body.shell_is_closed(sh)));
            warnings.push(format!(
                "f3d: body record {}{}: {} faces, {}, {} skipped faces, {} unknown edges",
                b.record,
                if b.top_level { " (top-level)" } else { "" },
                b.body.faces.len(),
                if closed { "closed" } else { "open" },
                b.skipped_faces,
                b.unknown_edges
            ));
        }
        let listed: Vec<String> = by_order.iter().map(|(r, n)| format!("{n} @{r}")).collect();
        warnings.push(format!("f3d: names for this blob: {}", if listed.is_empty() { "none".into() } else { listed.join(", ") }));
        {
            warnings.push(format!(
                "f3d: blob {} ({}): {} bodies, {} top-level, {} named, component {}",
                guid.chars().take(8).collect::<String>(),
                if from_history { "history copy" } else { "final copy" },
                blob.bodies.len(),
                chosen.len(),
                by_order.len(),
                component
            ));
        }
        for (i, b) in chosen.into_iter().enumerate() {
            let from_record = named.iter().find(|(r, _)| from_history && *r as usize == b.record).map(|(_, n)| (*n).clone());
            let from_order = names_fit.then(|| by_order.get(i).map(|(_, n)| (*n).clone())).flatten();
            let name = from_record.or(from_order).unwrap_or_else(|| {
                unnamed += 1;
                format!("Body{unnamed}")
            });
            for issue in b.issues.iter().take(3) {
                warnings.push(format!("{name}: {issue}"));
            }
            part.bodies.push((name, b.body.clone()));
        }
    }
    out
}

/// `BREP.<guid>.smb` -> `<guid>` (the name as it is when it is not of that form).
fn guid_of(file: &str) -> &str {
    let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let base = base.strip_prefix("BREP.").unwrap_or(base);
    base.strip_suffix(".smbh").or_else(|| base.strip_suffix(".smb")).unwrap_or(base)
}

/// A placement (cm) as an affine map in millimetres.
fn affine(m: &Mat4) -> Affine {
    let mut a = Affine::IDENTITY;
    for ((row, t), src) in a.m.iter_mut().zip(a.t.iter_mut()).zip(m.iter()) {
        row.copy_from_slice(&src[..3]);
        *t = src[3] * 10.0;
    }
    a
}

/// What a product of the STEP file holds: its name, the solids written into it, its children.
struct Product {
    pd: u64,
    rep: u64,
}

struct Writer<'a> {
    o: Out,
    ctx: u64,
    pc: u64,
    dc: u64,
    origin: u64,
    parts: &'a BTreeMap<u64, Part>,
    warnings: &'a mut Vec<String>,
    placed: usize,
}

impl Writer<'_> {
    /// A product named `name` holding the bodies of `component` placed by `at` (none for 0 and no component).
    fn product(&mut self, name: &str, component: Option<u64>, at: &Affine) -> Product {
        let mut items = vec![self.origin];
        if let Some(part) = component.and_then(|c| self.parts.get(&c)) {
            for (body_name, body) in &part.bodies {
                let placed_at = match &body.transform {
                    Some(t) => at.then_after(&Affine { m: t.m, t: t.t }),
                    None => *at,
                };
                let w = step::body(&mut self.o, body, &placed_at, body_name);
                self.placed += w.items.len();
                items.extend(w.items);
                self.warnings.extend(w.warnings);
            }
        }
        let list: Vec<String> = items.iter().map(|i| format!("#{i}")).collect();
        let rep = self.o.add(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',({}),#{})", list.join(","), self.ctx));
        let name = step::text(name);
        let product = self.o.add(format!("PRODUCT('{name}','{name}','',(#{}))", self.pc));
        let formation = self.o.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
        let pd = self.o.add(format!("PRODUCT_DEFINITION('design','',#{formation},#{})", self.dc));
        let shape = self.o.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
        self.o.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{shape},#{rep})"));
        Product { pd, rep }
    }

    /// `child` placed in `parent` where it already is (the geometry is written in the root's
    /// coordinates): an identity placement.
    fn link(&mut self, parent: &Product, child: &Product, id: usize, label: &str) {
        let label = step::text(label);
        let nauo = self.o.add(format!("NEXT_ASSEMBLY_USAGE_OCCURRENCE('{id}','{label}','',#{},#{},$)", parent.pd, child.pd));
        let shape = self.o.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{nauo})"));
        let op = self.o.add(format!("ITEM_DEFINED_TRANSFORMATION('','',#{},#{})", self.origin, self.origin));
        let rr = self.o.add(format!(
            "(REPRESENTATION_RELATIONSHIP('','',#{},#{})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{op})SHAPE_REPRESENTATION_RELATIONSHIP())",
            child.rep, parent.rep
        ));
        self.o.add(format!("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{rr},#{shape})"));
    }

    /// The occurrences under `parent`, each a product with its component's bodies, nested as the
    /// design nests them; `at` is where the parent component is in the root (mm).
    fn occurrences(&mut self, parent: &Product, nodes: &[OccurrenceNode], at: &Affine, top: bool, next_id: &mut usize, depth: usize) {
        if depth > 64 {
            self.warnings.push("components nested more than 64 deep were left out".into());
            return;
        }
        for node in nodes {
            let f3d = node.f3d.as_ref();
            // Top-level occurrences carry their placement in the root, nested ones in their parent.
            let local = if top { node.transform } else { f3d.and_then(|f| f.local_transform) };
            let here = at.then_after(&local.as_ref().map(affine).unwrap_or(Affine::IDENTITY));
            let component = f3d.and_then(|f| f.component_object);
            let name = if node.name.as_deref().unwrap_or("").is_empty() {
                node.component.clone().flatten().unwrap_or_else(|| "Component".into())
            } else {
                node.name.clone().unwrap_or_default()
            };
            let child = self.product(&name, component, &here);
            *next_id += 1;
            self.link(parent, &child, *next_id, &name);
            let children = node.children.as_deref().unwrap_or(&[]);
            self.occurrences(&child, children, &here, false, next_id, depth + 1);
        }
    }
}

/// The STEP file: a root product (the design) with the root component's bodies, and a product
/// per occurrence with its component's bodies, nested as in the design.
fn write(stem: &str, dump: Option<&Dump>, parts: &BTreeMap<u64, Part>, warnings: &mut Vec<String>) -> String {
    let mut o = Out::default();
    let ctx = step::context(&mut o, 1e-3);
    let app = o.add("APPLICATION_CONTEXT('automotive design')");
    o.add(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"));
    let pc = o.add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let dc = o.add(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"));
    let origin = o.placement([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let mut w = Writer { o, ctx, pc, dc, origin, parts, warnings, placed: 0 };
    let components = dump.and_then(|d| d.components.as_deref()).unwrap_or(&[]);
    let root_component = components.iter().find(|c| c.is_root == Some(true)).and_then(|c| c.f3d.as_ref()?.object_id);
    let occurrences = dump.and_then(|d| d.occurrences.as_deref()).unwrap_or(&[]);
    // The root component's bodies, and any whose component is not known, are the root's own.
    let root = w.product(stem, root_component.or(Some(0)), &Affine::IDENTITY);
    if root_component.is_some() && parts.get(&0).is_some_and(|p| !p.bodies.is_empty()) {
        let extra = w.product("Bodies", Some(0), &Affine::IDENTITY);
        w.link(&root, &extra, 1, "Bodies");
    }
    let mut next_id = 1usize;
    if occurrences.is_empty() {
        // No occurrence tree: every other component's bodies where they are.
        for (&c, part) in parts {
            if Some(c) == root_component || c == 0 || part.bodies.is_empty() {
                continue;
            }
            let name = if part.name.is_empty() { format!("Component {c}") } else { part.name.clone() };
            let child = w.product(&name, Some(c), &Affine::IDENTITY);
            next_id += 1;
            w.link(&root, &child, next_id, &name);
        }
    } else {
        w.occurrences(&root, occurrences, &Affine::IDENTITY, true, &mut next_id, 0);
    }
    if w.placed == 0 {
        w.warnings.push("no body could be written".into());
    }
    w.o.finish("Autodesk Fusion 360 (read by PureCAD)", "Fusion 360 design")
}

/// Mitcad's small ASM bodies written by its own writer (a cube, a cylinder, ...), for tests: no
/// file made by another program is needed.
#[doc(hidden)]
pub mod testdata {
    pub use mitcad_f3d::testdata::{cube_blob, cylinder_blob};
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(step: &str, entity: &str) -> usize {
        step.matches(&format!("={entity}(")).count()
    }

    /// Mitcad's synthetic 1 cm cube: one closed solid of 6 planar faces, 12 edges and 8 vertices,
    /// in millimetres, as a product of its own.
    #[test]
    fn a_cube_blob_is_written_as_one_closed_solid() {
        let read = blob_to_step("BREP.cube.smb", &testdata::cube_blob()).unwrap();
        let s = &read.step;
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        assert_eq!(count(s, "MANIFOLD_SOLID_BREP"), 1);
        assert_eq!(count(s, "CLOSED_SHELL"), 1);
        assert_eq!(count(s, "ADVANCED_FACE"), 6);
        assert_eq!(count(s, "PLANE"), 6);
        assert_eq!(count(s, "EDGE_CURVE"), 12);
        assert_eq!(count(s, "VERTEX_POINT"), 8);
        assert_eq!(count(s, "PRODUCT"), 1);
        assert!(s.contains("CARTESIAN_POINT('',(10.0,10.0,10.0))"), "the cube's far corner in mm");
        assert!(s.starts_with("ISO-10303-21;") && s.trim_end().ends_with("END-ISO-10303-21;"));
    }

    /// The synthetic cylinder (radius 1 cm, height 2 cm, a side face with no seam): a cylinder
    /// surface of radius 10 mm between two circles.
    #[test]
    fn a_cylinder_blob_keeps_its_exact_surfaces() {
        let read = blob_to_step("BREP.cylinder.smb", &testdata::cylinder_blob()).unwrap();
        let s = &read.step;
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        assert_eq!(count(s, "MANIFOLD_SOLID_BREP"), 1);
        assert_eq!(count(s, "ADVANCED_FACE"), 3);
        assert_eq!(count(s, "CYLINDRICAL_SURFACE"), 1);
        assert_eq!(count(s, "CIRCLE"), 2);
        assert!(s.contains("CYLINDRICAL_SURFACE(''") && s.contains(",10.0)"), "radius 10 mm");
    }

    #[test]
    fn names_are_escaped_as_step_text() {
        assert_eq!(step::text("Bracket 'A'"), "Bracket ''A''");
        assert_eq!(step::text("Träger"), "Tr\\X2\\00E4\\X0\\ger");
        assert_eq!(step::r(1.0), "1.0");
        assert_eq!(step::r(1e-7), "1E-7");
        assert_eq!(step::r(f64::NAN), "0.0");
    }

    #[test]
    fn only_f3d_names_are_fusion_designs() {
        assert!(is_f3d_path("/a/Part.F3D") && is_f3d_path("b.f3d"));
        assert!(!is_f3d_path("c.f3z") && !is_f3d_path("d.step") && !is_f3d_path("f3d"));
    }

    #[test]
    fn something_that_is_not_a_design_is_refused_in_words() {
        let e = read(b"not a zip", "x.f3d").unwrap_err();
        assert!(e.contains("not a Fusion 360 design"), "{e}");
    }
}
