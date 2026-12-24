//! Default ribbon structure shared by the UI and command discovery.

use crate::CommandSpec;

/// The tab a Form opens while it is edited.
pub const FORM_TAB: &str = "FORM";
/// The tab Assemble opens while an assembly is edited.
pub const ASSEMBLE_MODE_TAB: &str = "ASSEMBLE MODE";

pub struct Section {
    pub tab: &'static str,
    pub panel: &'static str,
    pub promoted: usize,
    pub ids: &'static [&'static str],
}

/// Parameters and Configurations stay on every design tab they were on before the ribbon
/// redesign (MODEL and SHEET METAL), on SKETCH while editing a sketch, on WELDMENTS, and in
/// MANAGE, their canonical home.
const CONFIGURE: &[&str] = &["parameters.change", "config.table", "config.configure"];

/// PureCAD: the groups every design tab ends with, as in Fusion. They hold what the ASSEMBLE,
/// INSERT and INSPECT tabs held; those tabs are no longer in the row (their sections stay, so
/// saved layouts and command destinations still resolve).
const ASSEMBLE_GROUP: &[&str] = &[
    "component.create",
    "joint.create",
    "joint.as_built",
    "component.from_bodies",
    "component.insert_design",
    "joint.origin",
    "joint.rigid_group",
    "assembly.constraint.create",
    "joint.limits",
    "joint.gear",
    "joint.rack_pinion",
    "joint.screw",
    "joint.cam",
    "joint.reach",
    "occurrence.move",
    "occurrence.ground",
    "component.capture_position",
    "component.revert_position",
    "joint.drive",
    "joint.motion_link",
    "motion.study",
    "motion.trace",
    "explode.create",
    "contact.enable_sets",
    "contact.check",
    "contact.enable_all",
    "contact.disable_all",
    "contact.create",
    "contact.edit",
    "contact.list",
    "parts.library",
];
const CONSTRUCT_GROUP: &[&str] = &["construct.plane", "construct.axis", "construct.point", "construct.plane.offset"];
const INSPECT_GROUP: &[&str] = &[
    "inspect.measure",
    "inspect.section",
    "inspect.interference",
    "inspect.center_of_mass",
    "component.properties",
    "inspect.draft",
    "inspect.accessibility",
    "inspect.compare",
    "inspect.zebra",
    "inspect.curvature_map",
    "inspect.curvature_comb",
    "inspect.isocurve",
    "inspect.minimum_radius",
    "inspect.environment_map",
    "inspect.continuity",
    "timeline.play",
    "timeline.dependents",
    "document.inspect",
];
const INSERT_GROUP: &[&str] = &[
    "component.insert_design",
    "canvas.insert",
    "file.insert_mesh",
    "file.insert_step",
    "pointcloud.insert",
    "sketch.insert_dxf",
    "sketch.insert_svg",
    "sketch.insert_airfoil",
    "canvas.decal",
    "canvas.edit",
    "parts.fastener",
    "parts.insert",
    "parts.resize",
    "pulley.insert",
    "file.save_mesh",
    "file.send_to_slicer",
    "component.update_links",
    "component.break_link",
];

/// Commands that stay for agents, MCP and scripts but are not offered to people: the sketch solves
/// itself after every edit, so a Solve button (and the search hit for it) only confuses; drawn 3D
/// points are moved with the triad that appears when one is clicked, not a Move button. People
/// reset every toolbar tab from Customize Toolbar, which asks first; the command never asks.
/// The bulk fit and explicit-knot spline commands need data the Sketch tools cannot collect.
/// [`destination`] gives none of these a place.
pub const AGENT_ONLY: &[&str] =
    &["sketch.solve", "sketch.move3d", "sketch.spline.control_knots", "sketch.spline.fit_tolerance", "view.toolbar_reset_all"];

pub const SECTIONS: &[Section] = &[
    Section {
        tab: "DRAWING LAYOUT",
        panel: "VIEWS",
        promoted: 4,
        ids: &[
            "drawing.view.base.planned",
            "drawing.view.section.planned",
            "drawing.view.detail.planned",
            "drawing.view.break",
            "drawing.view.auxiliary.planned",
            "drawing.view.pictorial",
            "drawing.view.draft",
            "drawing.view.flat_pattern",
        ],
    },
    Section {
        tab: "DRAWING LAYOUT",
        panel: "ARRANGE",
        promoted: 1,
        ids: &["drawing.views.align", "drawing.view.move_to_sheet.planned", "drawing.view.copy_to_sheet.planned"],
    },
    Section { tab: "DRAWING LAYOUT", panel: "INSERT", promoted: 3, ids: &["drawing.image", "drawing.sheet_sketch", "drawing.hatch"] },
    Section {
        tab: "DRAWING ANNOTATE",
        panel: "MEASURE",
        promoted: 3,
        ids: &[
            "drawing.dimension",
            "drawing.dimension.from_model.planned",
            "drawing.hole_callout.planned",
            "drawing.dimension.chain",
            "drawing.dimension.suggest",
        ],
    },
    // GD&T sits next to the dimensions (#26059); it may become its own tab once it has five tools.
    Section { tab: "DRAWING ANNOTATE", panel: "GD&T", promoted: 2, ids: &["drawing.gdt", "drawing.datum"] },
    Section { tab: "DRAWING ANNOTATE", panel: "NOTES", promoted: 2, ids: &["drawing.note", "drawing.leader", "drawing.note.chamfer"] },
    Section {
        tab: "DRAWING ANNOTATE",
        panel: "SYMBOLS",
        promoted: 4,
        ids: &["drawing.centre_mark", "drawing.centre_line", "drawing.surface_texture", "drawing.weld"],
    },
    Section {
        tab: "DRAWING ANNOTATE",
        panel: "ARRANGE",
        promoted: 3,
        ids: &["drawing.dimension.tidy", "drawing.annotations.align", "drawing.annotations.space"],
    },
    Section {
        tab: "DRAWING PARTS",
        panel: "ASSEMBLY",
        promoted: 3,
        ids: &["drawing.parts_list", "drawing.balloon", "drawing.balloon.auto", "assembly.bom", "drawing.parts_list.renumber"],
    },
    Section { tab: "DRAWING PARTS", panel: "TABLES", promoted: 2, ids: &["drawing.revision_table", "drawing.table.edit.planned"] },
    Section {
        tab: "DRAWING REVIEW",
        panel: "CHANGES",
        promoted: 3,
        ids: &["drawing.update.planned", "drawing.check.planned", "drawing.replace_model"],
    },
    Section {
        tab: "DRAWING REVIEW",
        panel: "REVISION",
        promoted: 3,
        ids: &["drawing.revision", "drawing.revise.planned", "drawing.revision.tag.add.planned"],
    },
    Section { tab: "DRAWING REVIEW", panel: "OUTPUT", promoted: 2, ids: &["drawing.export", "drawing.print"] },
    Section {
        tab: "MODEL",
        panel: "SKETCH",
        promoted: 1,
        ids: &[
            "sketch.create",
            "sketch.create3d",
            "sketch.edit",
            "sketch.line3d",
            "sketch.arc3d",
            "sketch.spline3d",
            "sketch.spline3d.control_point",
            "sketch.blend_curve3d",
            "sketch.point3d",
        ],
    },
    // Cell Grid cuts a sketch's area into a part, as Hole and Emboss do: it follows Hole in the menu.
    // PureCAD: as in Fusion, the patterns and Mirror are in Create, and Move/Copy and Align in
    // Modify; there is no Arrange group.
    Section {
        tab: "MODEL",
        panel: "CREATE",
        promoted: 4,
        ids: &[
            "solid.extrude",
            "solid.revolve",
            "solid.hole",
            "solid.pattern.rectangular",
            "solid.cell_grid",
            "solid.living_hinge",
            "solid.pattern.circular",
            "solid.pattern.path",
            "solid.mirror",
            "solid.rib",
            "solid.web",
            "solid.emboss",
            "solid.thread",
            "form.prototype.create",
        ],
    },
    Section {
        tab: "MODEL",
        panel: "MODIFY",
        promoted: 5,
        ids: &[
            "solid.press_pull",
            "solid.fillet",
            "solid.chamfer",
            "solid.shell",
            "solid.move",
            "solid.align",
            "scan.align",
            "solid.arrange",
            "sheet.convert",
            "solid.tab_slot",
        ],
    },
    // PureCAD: every design tab ends with the same groups, as in Fusion: Assemble, Configure,
    // Construct, Inspect, Insert and Select (`ASSEMBLE_GROUP` …). The pinned exit groups follow.
    Section { tab: "MODEL", panel: "ASSEMBLE", promoted: 3, ids: ASSEMBLE_GROUP },
    Section { tab: "MODEL", panel: "CONFIGURE", promoted: 2, ids: CONFIGURE },
    Section { tab: "MODEL", panel: "CONSTRUCT", promoted: 1, ids: CONSTRUCT_GROUP },
    Section { tab: "MODEL", panel: "INSPECT", promoted: 2, ids: INSPECT_GROUP },
    Section { tab: "MODEL", panel: "INSERT", promoted: 3, ids: INSERT_GROUP },
    Section { tab: "MODEL", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
    // Only while a component other than the design is active (`toolbar::panel_shown`), pinned at
    // the right as FINISH SKETCH is. The next group comes after it when both show.
    Section { tab: "MODEL", panel: "ACTIVE COMPONENT", promoted: 1, ids: &["component.activate.parent"] },
    // Only while a linked design is edited in place, pinned at the right as FINISH SKETCH is.
    Section { tab: "MODEL", panel: "FINISH EDITING", promoted: 1, ids: &["component.finish_edit"] },
    // Sketches drive surfaces too: New Sketch leads the tab, as on MODEL and SHEET METAL.
    Section { tab: "SURFACE", panel: "SKETCH", promoted: 1, ids: &["sketch.create"] },
    Section {
        tab: "SURFACE",
        panel: "FORMS",
        promoted: 3,
        ids: &[
            "form.prototype.create",
            "form.pipe",
            "form.surface",
            "form.extrude",
            "form.edit_face",
            "form.refined_weld",
            "form.blend.import",
            "form.blend.export",
        ],
    },
    Section {
        tab: "SURFACE",
        panel: "CREATE",
        promoted: 4,
        ids: &["surface.extrude", "surface.revolve", "surface.sweep", "surface.loft", "surface.thicken"],
    },
    Section {
        tab: "SURFACE",
        panel: "EDIT",
        promoted: 4,
        ids: &["surface.trim", "surface.untrim", "surface.extend", "surface.stitch", "solid.split_body"],
    },
    // PureCAD: Mesh is its own tab, as in Fusion (SolidCraft keeps its tools in a Surface group).
    Section { tab: "MESH", panel: "CREATE", promoted: 2, ids: &["file.insert_mesh", "pointcloud.insert"] },
    Section { tab: "MESH", panel: "MODIFY", promoted: 3, ids: &["mesh.reduce", "mesh.convert", "mesh.section_stack"] },
    Section { tab: "SURFACE", panel: "ASSEMBLE", promoted: 3, ids: ASSEMBLE_GROUP },
    Section { tab: "SURFACE", panel: "CONFIGURE", promoted: 2, ids: CONFIGURE },
    Section { tab: "SURFACE", panel: "CONSTRUCT", promoted: 1, ids: CONSTRUCT_GROUP },
    Section { tab: "SURFACE", panel: "INSPECT", promoted: 2, ids: INSPECT_GROUP },
    Section { tab: "SURFACE", panel: "INSERT", promoted: 3, ids: INSERT_GROUP },
    Section { tab: "SURFACE", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
    Section { tab: "MESH", panel: "ASSEMBLE", promoted: 3, ids: ASSEMBLE_GROUP },
    Section { tab: "MESH", panel: "CONFIGURE", promoted: 2, ids: CONFIGURE },
    Section { tab: "MESH", panel: "CONSTRUCT", promoted: 1, ids: CONSTRUCT_GROUP },
    Section { tab: "MESH", panel: "INSPECT", promoted: 2, ids: INSPECT_GROUP },
    Section { tab: "MESH", panel: "INSERT", promoted: 3, ids: INSERT_GROUP },
    Section { tab: "MESH", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
    // Fusion's Mesh tab ends with Export.
    Section { tab: "MESH", panel: "EXPORT", promoted: 1, ids: &["file.save_mesh"] },
    // PureCAD: Plastic is its own tab, as in Fusion: its rules, then the solid tools with the
    // plastic features (Boss, Snap Fit, Lip, Rest), which live here and not on Solid.
    Section { tab: "PLASTIC", panel: "SETUP", promoted: 2, ids: &["plastic.assign_rule", "plastic.manage_rules"] },
    Section { tab: "PLASTIC", panel: "SKETCH", promoted: 1, ids: &["sketch.create"] },
    Section {
        tab: "PLASTIC",
        panel: "CREATE",
        promoted: 7,
        ids: &[
            "solid.extrude",
            "solid.revolve",
            "solid.rib",
            "solid.web",
            "plastic.boss",
            "plastic.snap_fit",
            "plastic.lip",
            "plastic.rest",
            "solid.hole",
            "solid.emboss",
            "solid.thread",
            "solid.pattern.rectangular",
            "solid.mirror",
        ],
    },
    Section {
        tab: "PLASTIC",
        panel: "MODIFY",
        promoted: 5,
        ids: &["solid.press_pull", "solid.fillet", "solid.chamfer", "solid.shell", "solid.move", "solid.align"],
    },
    Section { tab: "PLASTIC", panel: "ASSEMBLE", promoted: 3, ids: ASSEMBLE_GROUP },
    Section { tab: "PLASTIC", panel: "CONFIGURE", promoted: 2, ids: CONFIGURE },
    Section { tab: "PLASTIC", panel: "CONSTRUCT", promoted: 1, ids: CONSTRUCT_GROUP },
    Section { tab: "PLASTIC", panel: "INSPECT", promoted: 2, ids: INSPECT_GROUP },
    Section { tab: "PLASTIC", panel: "INSERT", promoted: 3, ids: INSERT_GROUP },
    Section { tab: "PLASTIC", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
    // Assemble mode (#28099): Start opens its own tab, as Create Sketch opens SKETCH.
    Section { tab: "ASSEMBLE", panel: "ASSEMBLE MODE", promoted: 1, ids: &["assemble.begin"] },
    Section {
        tab: "ASSEMBLE",
        panel: "COMPONENTS",
        promoted: 4,
        ids: &["component.create", "component.from_bodies", "component.insert_design", "parts.library"],
    },
    Section {
        tab: "ASSEMBLE",
        panel: "JOINTS",
        promoted: 4,
        ids: &[
            "joint.create",
            "joint.as_built",
            "joint.origin",
            "joint.rigid_group",
            "assembly.constraint.create",
            "joint.limits",
            "joint.gear",
            "joint.rack_pinion",
            "joint.screw",
            "joint.cam",
            "joint.reach",
        ],
    },
    Section {
        tab: "ASSEMBLE",
        panel: "POSITION",
        promoted: 4,
        ids: &["occurrence.move", "occurrence.ground", "component.capture_position", "component.revert_position"],
    },
    Section {
        tab: "ASSEMBLE",
        panel: "MOTION",
        promoted: 4,
        ids: &["joint.drive", "joint.motion_link", "motion.study", "motion.trace", "explode.create"],
    },
    Section {
        tab: "ASSEMBLE",
        panel: "CONTACT",
        promoted: 2,
        ids: &["contact.enable_sets", "contact.check", "contact.enable_all", "contact.disable_all", "contact.create", "contact.edit", "contact.list"],
    },
    // The tab Assemble mode opens while it runs, as SKETCH opens for a sketch: the tools that
    // put parts together, and Finish and Cancel pinned at the right as on SKETCH. After the
    // ASSEMBLE sections, so every command keeps its home there.
    Section {
        tab: ASSEMBLE_MODE_TAB,
        panel: "JOINTS",
        promoted: 3,
        ids: &["joint.create", "joint.rigid_group", "joint.as_built", "assembly.constraint.create"],
    },
    Section { tab: ASSEMBLE_MODE_TAB, panel: "POSITION", promoted: 3, ids: &["occurrence.align", "occurrence.ground", "occurrence.move"] },
    Section { tab: ASSEMBLE_MODE_TAB, panel: "MOTION", promoted: 2, ids: &["explode.create", "joint.drive"] },
    // What a drag on a part moves (`drag_scope`), as the Navigation Bar's Drag menu: one button
    // opening the four choices, its icon the one chosen.
    Section { tab: ASSEMBLE_MODE_TAB, panel: "DRAG", promoted: 1, ids: &["assembly.drag_scope"] },
    Section { tab: ASSEMBLE_MODE_TAB, panel: "FINISH ASSEMBLE", promoted: 2, ids: &["assemble.finish", "assemble.cancel"] },
    // The tab a Form opens while it is edited (`environment::Form`): the cage tools, and Finish
    // and Cancel pinned at the right as on SKETCH. The buttons start the Form panel's own tools
    // (`forms_prototype::start_from_header`).
    // The ways to start a Form's shape from the design, as Form tools.
    Section { tab: FORM_TAB, panel: "CREATE", promoted: 3, ids: &["form.surface", "form.pipe", "form.extrude"] },
    Section {
        tab: FORM_TAB,
        panel: "EDIT",
        promoted: 4,
        ids: &["form.prototype.insert_edge", "form.prototype.insert_points", "form.prototype.weld", "form.prototype.unweld"],
    },
    Section { tab: FORM_TAB, panel: "SYMMETRY", promoted: 1, ids: &["form.prototype.make_symmetric"] },
    Section { tab: FORM_TAB, panel: "INSPECT", promoted: 1, ids: &["form.prototype.validate"] },
    Section { tab: FORM_TAB, panel: "FINISH FORM", promoted: 2, ids: &["form.prototype.commit", "form.prototype.close"] },
    Section {
        tab: "INSERT",
        panel: "FILES",
        promoted: 3,
        ids: &[
            "file.insert_step",
            "file.insert_mesh",
            "pointcloud.insert",
            "component.insert_design",
            "file.save_mesh",
            "file.send_to_slicer",
            "file.send_to_app",
        ],
    },
    Section { tab: "INSERT", panel: "IMAGES", promoted: 3, ids: &["canvas.insert", "canvas.decal", "canvas.edit"] },
    Section { tab: "INSERT", panel: "2D", promoted: 2, ids: &["sketch.insert_dxf", "sketch.insert_svg", "sketch.insert_airfoil"] },
    Section {
        tab: "INSERT",
        panel: "LIBRARY",
        promoted: 3,
        ids: &["parts.fastener", "parts.library", "parts.resize", "gear.insert", "parts.insert", "gear.edit", "pulley.insert", "generator.insert"],
    },
    Section { tab: "INSERT", panel: "LINKS", promoted: 2, ids: &["component.update_links", "component.break_link"] },
    // Notes (#1631) sit with Measure: both mark up the model where you point, for review.
    Section {
        tab: "INSPECT",
        panel: "MEASURE",
        promoted: 4,
        ids: &["inspect.measure", "note.add", "inspect.center_of_mass", "component.properties"],
    },
    Section { tab: "INSPECT", panel: "SECTION", promoted: 1, ids: &["inspect.section"] },
    Section {
        tab: "INSPECT",
        panel: "CHECK",
        promoted: 4,
        ids: &[
            "inspect.interference",
            "inspect.draft",
            "inspect.accessibility",
            "contact.check",
            "inspect.overhang",
            "inspect.compare",
            "inspect.socket_reach",
            "inspect.thickness",
        ],
    },
    Section {
        tab: "INSPECT",
        panel: "SURFACE QUALITY",
        promoted: 4,
        ids: &[
            "inspect.zebra",
            "inspect.curvature_map",
            "inspect.curvature_comb",
            "inspect.isocurve",
            "inspect.control_net",
            "inspect.minimum_radius",
            "inspect.environment_map",
            "inspect.continuity",
        ],
    },
    Section { tab: "INSPECT", panel: "HISTORY", promoted: 3, ids: &["timeline.play", "timeline.dependents", "document.inspect"] },
    // Annotations on the model (RFC 0025): the drawing's Annotate tab, in its order, with the model's
    // planes. Any tool here enters Annotate mode, which Finish or Cancel leaves, as a sketch does.
    // The sheet is a drawing's one plane; the model's are made and chosen first, as a sketch's is.
    Section { tab: "ANNOTATE", panel: "PLANE", promoted: 1, ids: &["annotation.plane.add"] },
    Section { tab: "ANNOTATE", panel: "MEASURE", promoted: 1, ids: &["sketch.dimension"] },
    Section { tab: "ANNOTATE", panel: "GD&T", promoted: 2, ids: &["annotation.frame.add", "annotation.datum.add"] },
    Section { tab: "ANNOTATE", panel: "NOTES", promoted: 1, ids: &["note.add"] },
    // Freehand marks on the model (owner 2026-12-07: the 3D Brush moves here from the sketch tabs).
    Section { tab: "ANNOTATE", panel: "MARKUP", promoted: 1, ids: &["sketch.brush_3d"] },
    Section { tab: "ANNOTATE", panel: "FINISH ANNOTATE", promoted: 2, ids: &["annotation.finish", "annotation.cancel"] },
    Section {
        tab: "MANAGE",
        panel: "PARAMETERS",
        promoted: 2,
        ids: &["parameters.change", "parameters.graph", "parameters.move", "parameters.import", "parameters.export"],
    },
    Section { tab: "MANAGE", panel: "CONFIGURATIONS", promoted: 2, ids: &["config.table", "config.configure", "config.rules", "config.preview"] },
    Section {
        tab: "MANAGE",
        panel: "MATERIALS",
        promoted: 2,
        ids: &["material.assign", "appearance.assign", "material.properties.validate", "library.inspect", "library.export", "library.apply"],
    },
    Section { tab: "MANAGE", panel: "RULES", promoted: 3, ids: &["sheet.manage_rules", "plastic.manage_rules", "plastic.assign_rule"] },
    Section {
        tab: "MANAGE",
        panel: "DESIGN",
        promoted: 2,
        ids: &["document.units", "timeline.compute_all", "edit.checkpoint", "edit.restore_checkpoint"],
    },
    Section {
        tab: "VIEW",
        panel: "VIEWS",
        promoted: 2,
        ids: &[
            "view.apply",
            "view.save",
            "view.rename",
            "view.delete",
            "view.list",
            "view.navigate",
            "view.fit",
            "view.home",
            "view.tool",
            "view.spin",
            "view.visual_style",
            "view.grid",
            "view.ground_shadow",
            "view.navigation_bar",
            "view.browser",
            "view.timeline",
            "view.ribbon_tabs_only",
        ],
    },
    Section { tab: "VIEW", panel: "SELECT", promoted: 0, ids: &[] },
    // PureCAD: the SKETCH tab is laid out as Fusion's: Create, Modify, Constraints, Configure,
    // Inspect, Insert, Select, then Finish Sketch. Pattern and Reference are no longer groups of
    // their own: Mirror leads Create's patterns and Project/Include follows them in its drop-down.
    Section {
        tab: "SKETCH",
        panel: "CREATE",
        promoted: 6,
        ids: &[
            "sketch.line",
            "sketch.rectangle.two_point",
            "sketch.circle.center",
            "sketch.spline.fit_point",
            "sketch.mirror",
            "sketch.dimension",
            // The drop-down, in Fusion's order; the families' other variants follow them.
            "sketch.arc.three_point",
            "sketch.polygon.inscribed",
            "sketch.ellipse",
            "sketch.slot.center_to_center",
            "sketch.conic",
            "sketch.point",
            "sketch.text",
            "sketch.pattern.circular",
            "sketch.pattern.rectangular",
            "sketch.project",
            "sketch.intersect",
            "sketch.include_3d",
            "sketch.project_to_surface",
            "sketch.intersection_curve",
            "sketch.spun_profile",
            "sketch.isoparametric_curve",
            "sketch.fit_curves_to_section",
            "sketch.construction_line",
            "sketch.infinite",
            "sketch.centerline",
        ],
    },
    Section {
        tab: "SKETCH",
        panel: "MODIFY",
        promoted: 4,
        ids: &[
            "sketch.fillet",
            "sketch.trim",
            "sketch.extend",
            "sketch.offset",
            "sketch.chamfer.equal_distance",
            "sketch.chamfer.two_distance",
            "sketch.chamfer.distance_angle",
            "sketch.break",
            "sketch.scale",
            "sketch.move",
            "sketch.transform",
            "sketch.copy",
            "sketch.cut",
            "sketch.paste",
            "sketch.blend_curve",
            "sketch.merge_lines",
            "sketch.group.make",
            // Change Parameters, as in Fusion's Modify menu; it also stays in Configure.
            "parameters.change",
        ],
    },
    // Shown as CONSTRAINTS (`tab_label`); the id stays CONSTRAIN for saved layouts and pins.
    Section {
        tab: "SKETCH",
        panel: "CONSTRAIN",
        promoted: 12,
        ids: &[
            // The gallery (`CONSTRAINT_GALLERY`), all promoted.
            "sketch.constraint.horizontal_vertical",
            "sketch.constraint.coincident",
            "sketch.constraint.tangent",
            "sketch.constraint.equal",
            "sketch.constraint.parallel",
            "sketch.constraint.perpendicular",
            "sketch.constraint.fix",
            "sketch.constraint.midpoint",
            "sketch.constraint.concentric",
            "sketch.constraint.collinear",
            "sketch.constraint.symmetry",
            "sketch.constraint.curvature",
            // Horizontal or Vertical alone, whichever way the line runs now: in the drop-down.
            "sketch.constraint.horizontal",
            "sketch.constraint.vertical",
            "sketch.constraint.polygon",
            "sketch.auto_constrain",
            "sketch.auto_constrain_from_datum",
            "sketch.constrainer",
            "sketch.construction",
            "sketch.group.make",
        ],
    },
    // Sketch dimensions are driven by parameters, so they are one click away while sketching.
    // Fusion's sketch tab: three Configure buttons, two Inspect, three Insert, one Finish Sketch;
    // the rest in each drop-down.
    Section { tab: "SKETCH", panel: "CONFIGURE", promoted: 3, ids: CONFIGURE },
    Section { tab: "SKETCH", panel: "INSPECT", promoted: 2, ids: &["inspect.measure", "sketch.inspect"] },
    // What can be brought into a sketch first; the rest of Insert follows, as on the design tabs.
    Section {
        tab: "SKETCH",
        panel: "INSERT",
        promoted: 3,
        ids: &["sketch.insert_dxf", "sketch.insert_svg", "canvas.insert", "canvas.decal", "canvas.edit", "sketch.insert_airfoil"],
    },
    Section { tab: "SKETCH", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
    Section { tab: "SKETCH", panel: "FINISH SKETCH", promoted: 1, ids: &["sketch.finish", "sketch.cancel"] },
    // New Sketch leads the tab, as on MODEL: a sheet part starts from a sketch (#3250).
    Section { tab: "SHEET METAL", panel: "SKETCH", promoted: 1, ids: &["sketch.create"] },
    Section {
        tab: "SHEET METAL",
        panel: "CREATE",
        promoted: 4,
        ids: &[
            "sheet.flange",
            "sheet.path_flange",
            "sheet.hem",
            "sheet.fold",
            "sheet.tab",
            "sheet.perforate",
            "sheet.hardware",
            "sheet.jog",
            "sheet.convert",
            "sheet.recognize",
        ],
    },
    Section { tab: "SHEET METAL", panel: "MODIFY", promoted: 2, ids: &["solid.fillet", "solid.chamfer"] },
    Section { tab: "SHEET METAL", panel: "FLAT", promoted: 3, ids: &["sheet.unfold", "sheet.refold", "sheet.flat_pattern"] },
    Section { tab: "SHEET METAL", panel: "OUTPUT", promoted: 2, ids: &["sheet.export_dxf", "sheet.export_bend_table"] },
    Section { tab: "SHEET METAL", panel: "RULES", promoted: 1, ids: &["sheet.manage_rules"] },
    Section { tab: "SHEET METAL", panel: "ASSEMBLE", promoted: 3, ids: ASSEMBLE_GROUP },
    Section { tab: "SHEET METAL", panel: "CONFIGURE", promoted: 2, ids: CONFIGURE },
    Section { tab: "SHEET METAL", panel: "CONSTRUCT", promoted: 1, ids: CONSTRUCT_GROUP },
    Section { tab: "SHEET METAL", panel: "INSPECT", promoted: 2, ids: INSPECT_GROUP },
    Section { tab: "SHEET METAL", panel: "INSERT", promoted: 3, ids: INSERT_GROUP },
    Section { tab: "SHEET METAL", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
    // A frame starts from a sketch of its lines; its profile sizes are often parameters.
    Section { tab: "WELDMENTS", panel: "SKETCH", promoted: 1, ids: &["sketch.create"] },
    Section {
        tab: "WELDMENTS",
        panel: "CREATE",
        promoted: 4,
        ids: &["frame.member", "weld.create", "frame.end_cap", "frame.plate", "frame.end_plate", "frame.gusset"],
    },
    Section { tab: "WELDMENTS", panel: "MODIFY", promoted: 1, ids: &["frame.rotate_member", "frame.trim"] },
    Section { tab: "WELDMENTS", panel: "ASSEMBLE", promoted: 3, ids: ASSEMBLE_GROUP },
    Section { tab: "WELDMENTS", panel: "CONFIGURE", promoted: 2, ids: CONFIGURE },
    Section { tab: "WELDMENTS", panel: "CONSTRUCT", promoted: 1, ids: CONSTRUCT_GROUP },
    Section { tab: "WELDMENTS", panel: "INSPECT", promoted: 2, ids: INSPECT_GROUP },
    Section { tab: "WELDMENTS", panel: "INSERT", promoted: 3, ids: INSERT_GROUP },
    Section { tab: "WELDMENTS", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
    // PureCAD's Manufacture workspace (manufacture_workspace.rs), Milling in Fusion's order.
    Section {
        tab: "CAM MILLING",
        panel: "SETUP",
        promoted: 2,
        ids: &[
            "cam.setup.new",
            "cam.nc_program.new",
            "cam.folder.new",
            "cam.pattern.new",
            "cam.manual_nc",
            "cam.probe_wcs",
            "cam.data.insert",
            "cam.model.new",
        ],
    },
    Section {
        tab: "CAM MILLING",
        panel: "2D",
        promoted: 3,
        ids: &[
            "cam.2d.face",
            "cam.2d.adaptive",
            "cam.2d.contour",
            "cam.2d.pocket",
            "cam.2d.slot",
            "cam.2d.trace",
            "cam.2d.thread",
            "cam.2d.bore",
            "cam.2d.circular",
            "cam.2d.engrave",
            "cam.2d.chamfer",
        ],
    },
    Section {
        tab: "CAM MILLING",
        panel: "3D",
        promoted: 6,
        ids: &[
            "cam.3d.adaptive",
            "cam.3d.steep_shallow",
            "cam.3d.flat",
            "cam.3d.parallel",
            "cam.3d.scallop",
            "cam.3d.contour",
            "cam.3d.pocket",
            "cam.3d.roughing_3plus2",
            "cam.3d.ramp",
            "cam.3d.pencil",
            "cam.3d.horizontal",
            "cam.3d.spiral",
            "cam.3d.radial",
            "cam.3d.morphed_spiral",
            "cam.3d.project",
            "cam.3d.blend",
            "cam.3d.morph",
            "cam.3d.corner",
            "cam.3d.flow",
            "cam.3d.deburr",
            "cam.3d.geodesic",
        ],
    },
    Section { tab: "CAM MILLING", panel: "DRILLING", promoted: 2, ids: &["cam.drill", "cam.drill.recognize"] },
    Section {
        tab: "CAM MILLING",
        panel: "MULTI-AXIS",
        promoted: 2,
        ids: &[
            "cam.multi_axis.swarf",
            "cam.multi_axis.rotary_pocket",
            "cam.multi_axis.roughing",
            "cam.multi_axis.advanced_swarf",
            "cam.multi_axis.contour",
            "cam.multi_axis.rotary_parallel",
            "cam.multi_axis.rotary_contour",
            "cam.multi_axis.finishing",
        ],
    },
    Section {
        tab: "CAM MILLING",
        panel: "MODIFY",
        promoted: 5,
        ids: &["cam.toolpath.trim", "cam.toolpath.delete_passes", "cam.toolpath.leads_links", "cam.tool.replace", "cam.toolpath.entry_positions"],
    },
    Section {
        tab: "CAM MILLING",
        panel: "ACTIONS",
        promoted: 3,
        ids: &["cam.simulate.machine", "cam.post", "cam.setup_sheet", "cam.generate", "cam.simulate", "cam.machining_time"],
    },
    Section {
        tab: "CAM MILLING",
        panel: "MANAGE",
        promoted: 5,
        ids: &[
            "cam.tools",
            "cam.stock_materials",
            "cam.machines",
            "cam.posts",
            "cam.templates",
            "cam.form_mill",
            "cam.solid_holder",
            "cam.tasks",
            "cam.defaults.export",
            "cam.defaults.import",
            "cam.defaults.reset",
        ],
    },
    Section { tab: "CAM MILLING", panel: "INSPECT", promoted: 1, ids: INSPECT_GROUP },
    Section { tab: "CAM MILLING", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
    // PureCAD's Turning tab (CAM phase 3, cmd/cam_turning.rs).
    Section { tab: "CAM TURNING", panel: "SETUP", promoted: 1, ids: &["cam.turning.setup.new"] },
    Section {
        tab: "CAM TURNING",
        panel: "TURNING",
        promoted: 4,
        ids: &[
            "cam.turning.face",
            "cam.turning.profile_roughing",
            "cam.turning.profile_finishing",
            "cam.turning.groove",
            "cam.turning.thread",
            "cam.turning.bore",
            "cam.turning.chamfer",
            "cam.turning.part_off",
        ],
    },
    Section { tab: "CAM TURNING", panel: "ACTIONS", promoted: 3, ids: &["cam.turning.generate", "cam.turning.simulate", "cam.turning.post"] },
    Section { tab: "CAM TURNING", panel: "MANAGE", promoted: 1, ids: &["cam.turning.tools"] },
    // Fabrication: laser, plasma and waterjet cutting (`cam_cutting.rs`).
    Section { tab: "CAM FABRICATION", panel: "SETUP", promoted: 1, ids: &["cam.cutting.setup", "cam.nc_program.new"] },
    Section { tab: "CAM FABRICATION", panel: "CUTTING", promoted: 1, ids: &["cam.cutting.profile"] },
    Section {
        tab: "CAM FABRICATION",
        panel: "ACTIONS",
        promoted: 3,
        ids: &["cam.simulate", "cam.post", "cam.generate", "cam.setup_sheet", "cam.machining_time"],
    },
    Section { tab: "CAM FABRICATION", panel: "MANAGE", promoted: 2, ids: &["cam.tools", "cam.cutting.tool", "cam.posts"] },
    Section { tab: "CAM FABRICATION", panel: "INSPECT", promoted: 1, ids: INSPECT_GROUP },
    Section { tab: "CAM FABRICATION", panel: "SELECT", promoted: 1, ids: &["select.filter"] },
];

const LEGACY_SURFACE_CREATE: Section =
    Section { tab: "SURFACE", panel: "CREATE", promoted: 4, ids: &["surface.extrude", "surface.revolve", "surface.sweep", "surface.loft"] };
const LEGACY_SURFACE_CONVERT: Section =
    Section { tab: "SURFACE", panel: "CONVERT", promoted: 2, ids: &["surface.thicken", "mesh.convert", "mesh.reduce", "mesh.section_stack"] };

// Migration data only: Render commands remain registered, but have no live ribbon sections.
const LEGACY_RENDER_SECTIONS: &[Section] = &[
    Section {
        tab: "RENDER APPEARANCE",
        panel: "APPEARANCE",
        promoted: 3,
        ids: &[
            "render.library.appearance.apply",
            "render.library.surface.bind",
            "render.aging.describe",
            "render.library.surface.prepare",
            "render.library.surface.unbind",
            "render.library.physical.prepare",
        ],
    },
    Section {
        tab: "RENDER SCENE",
        panel: "STUDIO",
        promoted: 3,
        ids: &[
            "render.preset.resolve",
            "render.library.studio.prepare",
            "render.library.studio.apply",
            "render.preset.apply",
            "render.library.environment.apply",
        ],
    },
    Section { tab: "RENDER SCENE", panel: "LIGHTS", promoted: 1, ids: &["render.lights.solo"] },
    Section {
        tab: "RENDER SCENE",
        panel: "STAGE",
        promoted: 2,
        ids: &["render.stage.ground", "render.stage.backdrop", "render.stage.clear", "render.hdr.inspect", "render.settings.capture_hdr"],
    },
    Section {
        tab: "RENDER CAMERA",
        panel: "SHOTS",
        promoted: 3,
        ids: &["render.settings.get", "render.settings.set", "render.shot.duplicate", "render.shot.rename", "render.shot.remove"],
    },
    Section { tab: "RENDER CAMERA", panel: "VIEW", promoted: 2, ids: &["render.settings.apply", "render.scene"] },
    Section { tab: "RENDER CAMERA", panel: "LENS", promoted: 1, ids: &["render.camera.get", "render.camera.set"] },
    Section { tab: "RENDER CAMERA", panel: "FRAME", promoted: 1, ids: &["render.camera.fit"] },
    Section { tab: "RENDER", panel: "IMAGE", promoted: 2, ids: &["render.quality.prepare", "render.effects.describe"] },
    Section { tab: "RENDER", panel: "RENDER", promoted: 2, ids: &["render.start", "render.preflight", "render.cancel"] },
    Section {
        tab: "RENDER",
        panel: "RESULT",
        promoted: 2,
        ids: &["render.export", "render.result.regrade", "render.compare", "render.status", "render.backends"],
    },
    Section { tab: "RENDER", panel: "BATCH", promoted: 1, ids: &["render.batch"] },
];

/// Compact source labels for painted big buttons only. Menus, search and tooltips
/// retain the engine label. Route these through `tr_label`, like other UI labels.
pub const RIBBON_LABELS: &[(&str, &str)] = &[
    // PureCAD: the Select group's button opens the selection filter, as its label does.
    ("select.filter", "Select"),
    ("render.batch", "All Shots"),
    ("render.cancel", "Cancel"),
    ("render.export", "Export Image"),
    ("render.result.regrade", "Regrade"),
    ("render.quality.prepare", "Quality"),
    ("render.settings.set", "Save Shot"),
    ("render.aging.describe", "Aging"),
    ("render.effects.describe", "Effects"),
    ("render.camera.fit", "Frame"),
    ("render.camera.get", "Camera"),
    ("render.preset.resolve", "Studios"),
    ("render.settings.get", "Shots"),
    ("render.library.appearance.apply", "Materials"),
    ("render.library.surface.bind", "Surface Maps"),
    ("render.library.studio.prepare", "Light Rigs"),
    ("render.library.studio.apply", "Edit Lights"),
    ("render.library.environment.apply", "HDR Library"),
    ("render.stage.backdrop", "Backgrounds"),
    ("render.stage.ground", "Ground"),
    ("render.settings.apply", "Saved Camera"),
    ("render.preflight", "Check"),
    ("annotation.cancel", "Cancel"),
    ("annotation.datum.add", "Datum"),
    ("annotation.finish", "Finish"),
    ("annotation.frame.add", "GD&T"),
    ("annotation.plane.add", "Plane"),
    ("appearance.assign", "Appearance"),
    ("assemble.begin", "Start"),
    ("assemble.cancel", "Cancel"),
    ("assemble.finish", "Finish"),
    ("assembly.drag_scope", "Drag"),
    ("component.activate.parent", "Parent"),
    ("component.capture_position", "Capture Pos."),
    ("component.create", "New Comp."),
    ("component.from_bodies", "From Bodies"),
    ("component.insert_design", "Insert"),
    ("component.properties", "Properties"),
    ("component.revert_position", "Revert Pos."),
    ("config.table", "Config Table"),
    ("contact.check", "Contact"),
    ("contact.enable_sets", "Contact Sets"),
    ("document.inspect", "Inspect"),
    ("drawing.annotations.align", "Align"),
    ("drawing.annotations.space", "Space"),
    ("drawing.check.planned", "Check Drawing"),
    ("drawing.datum", "Datum"),
    ("drawing.dimension", "Dimension"),
    ("drawing.dimension.from_model.planned", "Model Dims."),
    ("drawing.export", "Export"),
    ("drawing.gdt", "GD&T"),
    ("drawing.hole_callout.planned", "Hole Callout"),
    ("drawing.image", "Image"),
    ("drawing.leader", "Leader Note"),
    ("drawing.note", "Note"),
    ("drawing.replace_model", "Replace"),
    ("drawing.print", "Print"),
    ("drawing.revise.planned", "Issue Rev."),
    ("drawing.revision", "Add Revision"),
    ("drawing.revision_table", "Revision Tbl."),
    ("drawing.surface_texture", "Surface Text."),
    ("drawing.table.edit.planned", "Edit Table"),
    ("drawing.update.planned", "Update"),
    ("drawing.view.flat_pattern", "Flat Pattern"),
    ("drawing.view.section.planned", "Section View"),
    ("document.units", "Units"),
    ("explode.create", "Explode"),
    ("form.prototype.insert_edge", "Insert Edge"),
    ("form.prototype.insert_points", "Insert Point"),
    ("form.prototype.make_symmetric", "Symmetric"),
    ("form.prototype.validate", "Check"),
    ("frame.rotate_member", "Rotate"),
    ("frame.trim", "Trim"),
    ("generator.insert", "Ordering Code"),
    ("inspect.accessibility", "Access"),
    ("inspect.center_of_mass", "Mass Center"),
    ("inspect.curvature_comb", "Curv. Comb"),
    ("inspect.curvature_map", "Curvature"),
    ("inspect.draft", "Draft"),
    ("inspect.interference", "Interference"),
    ("inspect.isocurve", "Isocurve"),
    ("inspect.overhang", "Overhang"),
    ("inspect.section", "Section"),
    ("inspect.socket_reach", "Socket Reach"),
    ("inspect.zebra", "Zebra"),
    ("joint.as_built", "As-Built"),
    ("material.assign", "Material"),
    // The drawing's Annotate tab says Note; the model's says the same.
    ("note.add", "Note"),
    ("occurrence.align", "Align"),
    ("occurrence.move", "Move"),
    ("parameters.change", "Parameters"),
    ("parameters.graph", "Param. Graph"),
    ("parts.fastener", "Fastener"),
    ("parts.library", "Parts"),
    ("parts.resize", "Resize Part"),
    ("pulley.insert", "Pulley"),
    ("plastic.assign_rule", "Assign Rule"),
    ("plastic.manage_rules", "Plastic Rules"),
    ("pointcloud.insert", "Point Clouds"),
    ("render.scene", "Scene"),
    ("sheet.export_bend_table", "Bend Table"),
    ("sheet.export_dxf", "Export DXF"),
    ("sheet.flat_pattern", "Flat Pattern"),
    ("sheet.manage_rules", "Sheet Rules"),
    ("sheet.path_flange", "Path"),
    ("frame.plate", "Plate"),
    ("sketch.cancel", "Cancel"),
    ("sketch.circle.center", "Circle"),
    ("sketch.constraint.coincident", "Coincident"),
    ("sketch.constraint.horizontal_vertical", "Horiz./Vert."),
    ("sketch.construction_line", "X-Lines"),
    ("sketch.create", "New Sketch"),
    ("sketch.dimension", "Dimension"),
    ("sketch.finish", "Finish Sketch"),
    ("sketch.brush_3d", "3D Brush"),
    ("sketch.inspect", "Sketch Report"),
    ("sketch.pattern.circular", "Circular"),
    ("sketch.pattern.rectangular", "Rectangular"),
    ("sketch.rectangle.two_point", "Rectangle"),
    ("sketch.spline.fit_point", "Spline"),
    ("solid.move", "Move / Copy"),
    ("solid.pattern.rectangular", "Pattern"),
    ("surface.extrude", "Extrude"),
    ("surface.revolve", "Revolve"),
    ("surface.sweep", "Sweep"),
    ("surface.loft", "Loft"),
    ("timeline.dependents", "Dependents"),
    ("view.apply", "Restore View"),
    ("view.save", "Save View"),
    // PureCAD's Turning tab (CAM phase 3): its promoted operations, named short.
    ("cam.turning.profile_roughing", "Roughing"),
    ("cam.turning.profile_finishing", "Finishing"),
    ("cam.turning.groove", "Groove"),
];

pub fn ribbon_button_label(command: &CommandSpec) -> &str {
    RIBBON_LABELS.iter().find(|(id, _)| *id == command.id).map_or(command.label, |(_, label)| *label)
}

/// Registry placement → default ribbon destination, after explicit id overrides.
pub const PLACEMENTS: &[(&str, &str, &str, &str)] = &[
    ("SOLID", "CREATE", "MODEL", "CREATE"),
    ("SOLID", "MODIFY", "MODEL", "MODIFY"),
    ("SOLID", "CONSTRUCT", "MODEL", "CONSTRUCT"),
    ("SOLID", "ASSEMBLE", "ASSEMBLE", "JOINTS"),
    ("SOLID", "POSITION", "ASSEMBLE", "POSITION"),
    ("SOLID", "CONFIGURE", "MANAGE", "CONFIGURATIONS"),
    ("SOLID", "INSPECT", "INSPECT", "CHECK"),
    ("SOLID", "INSERT", "INSERT", "FILES"),
    ("SURFACE", "CREATE", "SURFACE", "CREATE"),
    ("SURFACE", "MODIFY", "SURFACE", "EDIT"),
    ("SURFACE", "INSPECT", "INSPECT", "SURFACE QUALITY"),
    ("SKETCH", "CREATE", "SKETCH", "CREATE"),
    ("SKETCH", "MODIFY", "SKETCH", "MODIFY"),
    // PureCAD: the sketch's patterns and Project/Include are in its Create group, as in Fusion.
    ("SKETCH", "PATTERN", "SKETCH", "CREATE"),
    ("SKETCH", "REFERENCE", "SKETCH", "CREATE"),
    ("SKETCH", "CONSTRAINTS", "SKETCH", "CONSTRAIN"),
    ("SKETCH", "INSERT", "INSERT", "IMAGES"),
    ("SKETCH", "INSPECT", "INSPECT", "SURFACE QUALITY"),
    ("SKETCH", "FINISH SKETCH", "SKETCH", "FINISH SKETCH"),
    ("SHEET METAL", "CREATE", "SHEET METAL", "CREATE"),
    ("SHEET METAL", "MODIFY", "SHEET METAL", "FLAT"),
    ("WELDMENTS", "CREATE", "WELDMENTS", "CREATE"),
    ("WELDMENTS", "MODIFY", "WELDMENTS", "MODIFY"),
    ("PLASTIC", "CREATE", "PLASTIC", "CREATE"),
    ("PLASTIC", "SETUP", "PLASTIC", "SETUP"),
    ("MESH", "MODIFY", "INSERT", "FILES"),
    ("RENDER", "SCENE", "RENDER CAMERA", "SHOTS"),
    ("RENDER", "IMAGE", "RENDER", "RENDER"),
];

pub fn panels(tab: &str) -> Vec<&'static str> {
    SECTIONS.iter().filter(|s| s.tab == tab).map(|s| s.panel).collect()
}

pub fn destination(c: &CommandSpec) -> Option<(&'static str, &'static str)> {
    if c.id.starts_with("render.") || c.tab.starts_with("RENDER") || c.id == "view.shots_strip" || AGENT_ONLY.contains(&c.id) {
        return None;
    }
    legacy_render_destination(c).filter(|(tab, _)| !tab.starts_with("RENDER"))
}

pub fn legacy_render_destination(c: &CommandSpec) -> Option<(&'static str, &'static str)> {
    // A few shared commands have a canonical home that differs from their first occurrence.
    let primary = match c.id {
        "assembly.bom" => Some(("INSPECT", "CHECK")),
        "sheet.flat_pattern" => Some(("SHEET METAL", "FLAT")),
        "sheet.manage_rules" => Some(("MANAGE", "RULES")),
        "sheet.convert" | "solid.split_body" => Some(("MODEL", "MODIFY")),
        // Create Form is on the Model tab too, where it starts a solid Form.
        "form.prototype.create" => Some(("SURFACE", "FORMS")),
        "parameters.change" => Some(("MANAGE", "PARAMETERS")),
        "file.insert_mesh" | "file.save_mesh" => Some(("INSERT", "FILES")),
        "config.table" | "config.configure" => Some(("MANAGE", "CONFIGURATIONS")),
        _ => None,
    };
    primary
        .or_else(|| SECTIONS.iter().chain(LEGACY_RENDER_SECTIONS).find(|s| s.ids.contains(&c.id)).map(|s| (s.tab, s.panel)))
        .or_else(|| PLACEMENTS.iter().find(|(t, p, ..)| *t == c.tab && *p == c.panel).map(|(_, _, t, p)| (*t, *p)))
}

/// Ordered menu commands, with the promoted commands first. Empty sections are omitted by
/// panel_lists, except the selection filter, which has its own existing controls.
pub fn layout<'a>(tab: &str, panel: &str, specs: &[&'a CommandSpec]) -> Option<(Vec<&'a CommandSpec>, usize)> {
    layout_for(tab, panel, specs, false)
}

pub fn layout_for<'a>(tab: &str, panel: &str, specs: &[&'a CommandSpec], legacy_surface: bool) -> Option<(Vec<&'a CommandSpec>, usize)> {
    let section = if legacy_surface && tab == "SURFACE" {
        match panel {
            "CREATE" => &LEGACY_SURFACE_CREATE,
            "CONVERT" => &LEGACY_SURFACE_CONVERT,
            "MESH" => return None,
            _ => SECTIONS.iter().find(|s| s.tab == tab && s.panel == panel)?,
        }
    } else {
        SECTIONS.iter().find(|s| s.tab == tab && s.panel == panel)?
    };
    let mut out: Vec<_> = section.ids.iter().filter_map(|id| specs.iter().find(|c| c.id == *id).copied()).collect();
    // PureCAD: a design tab's Assemble, Inspect and Insert group also lists any command whose home
    // is on the ASSEMBLE, INSPECT or INSERT tab, which are no longer in the row.
    let shared_home = matches!(section.panel, "ASSEMBLE" | "INSPECT" | "INSERT") && section.tab != section.panel;
    for c in specs.iter().filter(|c| {
        (destination(c) == Some((section.tab, section.panel)) || (shared_home && destination(c).is_some_and(|(t, _)| t == section.panel)))
            && !(legacy_surface && tab == "SURFACE" && panel == "CREATE" && c.id == "surface.thicken")
    }) {
        if !out.iter().any(|o| o.id == c.id) {
            out.push(*c);
        }
    }
    Some((out, section.promoted))
}

/// Old keys may be split across sections. Resolve each saved button by the same command map;
/// unknown command ids follow the old panel's default destination.
pub fn legacy_destination(tab: &str, panel: &str, id: &str) -> Option<(&'static str, &'static str)> {
    legacy_panel(tab, panel)?;
    crate::find_command(id).and_then(destination).or_else(|| legacy_panel(tab, panel))
}

pub fn legacy_panel(tab: &str, panel: &str) -> Option<(&'static str, &'static str)> {
    if panel == "SELECT" && matches!(tab, "SOLID" | "SURFACE" | "MESH" | "SHEET METAL" | "PLASTIC" | "UTILITIES" | "SKETCH") {
        return Some(("VIEW", "SELECT"));
    }
    PLACEMENTS.iter().find(|(t, p, ..)| *t == tab && *p == panel).map(|(_, _, t, p)| (*t, *p)).or(match (tab, panel) {
        ("PLASTIC" | "SHEET METAL", "MODIFY") => Some(("MODEL", "MODIFY")),
        ("PLASTIC" | "SHEET METAL" | "SURFACE" | "MESH", "ASSEMBLE") => Some(("ASSEMBLE", "JOINTS")),
        ("PLASTIC" | "SHEET METAL" | "SURFACE" | "MESH", "CONSTRUCT") => Some(("MODEL", "CONSTRUCT")),
        ("PLASTIC" | "SHEET METAL" | "SURFACE" | "MESH", "INSPECT") => Some(("INSPECT", "CHECK")),
        ("PLASTIC" | "SHEET METAL" | "SURFACE" | "MESH", "INSERT") => Some(("INSERT", "FILES")),
        ("MESH", "PREPARE") => Some(("MESH", "MODIFY")),
        // PureCAD: the Arrange group's tools went to Create and Modify, as in Fusion.
        ("MODEL", "ARRANGE") => Some(("MODEL", "MODIFY")),
        ("SURFACE", "MESH") => Some(("MESH", "MODIFY")),
        ("UTILITIES", "MAKE" | "ADD-INS" | "UTILITY") => Some(("MANAGE", "DESIGN")),
        ("UTILITIES", "INSPECT") => Some(("INSPECT", "CHECK")),
        _ => None,
    })
}

/// One default placement, before user customisation or responsive overflow.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct Placement {
    pub tab: String,
    pub group: String,
    pub label: String,
    /// True for a group menu entry rather than a promoted button.
    pub in_menu: bool,
}

fn word_cased(name: &str) -> String {
    name.split_whitespace()
        .map(|word| {
            let lower = word.to_lowercase();
            let mut chars = lower.chars();
            chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// All built-in default placements; no window, translation, or session is needed.
pub fn placements(id: &str) -> Vec<Placement> {
    static ALL: std::sync::OnceLock<std::collections::BTreeMap<&'static str, Vec<Placement>>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let specs = crate::command_specs();
        let mut all = std::collections::BTreeMap::<_, Vec<_>>::new();
        for section in SECTIONS {
            if let Some((commands, promoted)) = layout(section.tab, section.panel, &specs) {
                for (index, command) in commands.iter().enumerate() {
                    let in_menu = index >= promoted;
                    all.entry(command.id).or_default().push(Placement {
                        tab: word_cased(match section.tab {
                            "DRAWING LAYOUT" => "Layout",
                            "DRAWING ANNOTATE" => "Annotate",
                            "DRAWING PARTS" => "Parts & Tables",
                            "DRAWING REVIEW" => "Review",
                            tab => tab,
                        }),
                        group: word_cased(section.panel),
                        label: if in_menu { command.label } else { ribbon_button_label(command) }.into(),
                        in_menu,
                    });
                }
            }
        }
        all
    })
    .get(id)
    .cloned()
    .unwrap_or_default()
}
