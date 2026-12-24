//! PureCAD's Manufacture workspace: CAM setups, their operations, toolpaths and G-code.
//!
//! The design keeps the setups and operations ([`solidcraft_doc::cam`]); this module turns them
//! into the CAM crate's operations (`solidcraft_cam`, from MitCad) in the setup's work coordinates
//! and back into toolpaths and programs. Work coordinates: X and Y as the model's, Z up, zero at
//! the setup's stock point. Operations cut sketch profiles drawn on a plane parallel to the XY
//! plane; the stock box is the setup's bodies' exact bounds with the setup's offsets.
// PureCAD: CAM keeps the platform's maths, as crates/cam does (see its lib.rs).
#![allow(clippy::disallowed_methods)]

use serde_json::{Value, json};
use solidcraft_cam as cam;
use solidcraft_doc::cam::{
    AxisDir, CamChain, CamChainKind, CamEntry, CamLead, CamLeadOut, CamOperation, CamOperationKind, CamPasses, CamPoint, CamProfiles,
    CamRadialPasses, CamSetup, CamTabs, CamTool, CamToolShape, ChainExtension, ChainLoops, ChainSide, Compensation, ContourSide, CutDirection,
    Height, HeightFrom, HighFeedMode, OriginOn, StockMode, StockOffsetMode, StockPoint, StockPosition, WcsMode,
};
use solidcraft_doc::cam::{CamHoleCycle, CamManualNc, CamPattern, Surface3dMethod, TraceSide};
use solidcraft_doc::cam_outline::WorkPlane as Plane;
use solidcraft_doc::construct::GeoRef;
use solidcraft_doc::{ProfileSel, SolvedSketch};
use solidcraft_geom::{Seg2ArcFit, Seg2Geom};

use super::CommandSpec;
use crate::params::bad;
use crate::schema::TypedContract;
use crate::schema::cam::{
    ChainLoopParams, HeightParams, HolesParams, LibraryCopy, LibraryRef, LibraryTool, ManualNcParams, OperationParams, OperationRef, PatternParams,
    PostParams, SetupItemRef, SetupParams, SetupRef, SetupSheetParams, SimulateParams, ToolFile, ToolParams, ToolPut, ToolRef,
};
use crate::{Result, Session};

const MILLING: &str = "CAM MILLING";
/// Setups a design may hold, and operations a setup may hold.
const MAX_SETUPS: usize = 100;
const MAX_OPERATIONS: usize = 500;

const SETUP: TypedContract<SetupParams> = TypedContract::new();
const OPERATION: TypedContract<OperationParams> = TypedContract::new();
const SETUP_REF: TypedContract<SetupRef> = TypedContract::new();
const SIMULATE: TypedContract<SimulateParams> = TypedContract::new();
const OPERATION_REF: TypedContract<OperationRef> = TypedContract::new();
const POST: TypedContract<PostParams> = TypedContract::new();
const SHEET: TypedContract<SetupSheetParams> = TypedContract::new();
const HOLES: TypedContract<HolesParams> = TypedContract::new();
const CHAIN_LOOP: TypedContract<ChainLoopParams> = TypedContract::new();
const PATTERN: TypedContract<PatternParams> = TypedContract::new();
const SETUP_ITEM: TypedContract<SetupItemRef> = TypedContract::new();
const MANUAL: TypedContract<ManualNcParams> = TypedContract::new();
const TOOL: TypedContract<ToolParams> = TypedContract::new();
const TOOL_REF: TypedContract<ToolRef> = TypedContract::new();
const TOOL_FILE: TypedContract<ToolFile> = TypedContract::new();
const NONE: TypedContract<crate::schema::cam::NoParams> = TypedContract::new();
const LIBRARY: TypedContract<LibraryRef> = TypedContract::new();
const PUT: TypedContract<ToolPut> = TypedContract::new();
const LIBRARY_TOOL: TypedContract<LibraryTool> = TypedContract::new();
const COPY: TypedContract<LibraryCopy> = TypedContract::new();
/// Tool libraries a computer may keep.
const MAX_LIBRARIES: usize = 200;
/// Tools a library may hold.
const MAX_TOOLS: usize = 1000;

/// The 3D operations' parameters.
const SURFACE_PARAMS: &str = "setup?: id; tool_diameter?: mm (a flat end mill roughing, a ball end mill finishing); depth?: mm under the \
     stock's top (none: to the bodies' bottom); stepover?: mm; angle?: Parallel's and Steep and Shallow's passes (degrees from X); \
     slope?: Parallel's steepest, 3D Contour's shallowest, Steep and Shallow's threshold (degrees); center?: [x, y] (Radial, Spiral); \
     tolerance?: mm (the bodies are meshed within it); and the other operations' tool, heights and passes parameters → operation: id, \
     setup: id. Cut against a mesh of the bodies, as Fusion's 3D operations are";

const OP_PARAMS: &str = "setup?: id (default the last setup); name?; tool_diameter?: mm (default 6, a drill 5); tool_number?; flutes?; \
                         flute_length?: mm; rpm?; feed?: mm/min; plunge_feed?: mm/min; step_down?: mm; stock_to_leave?: mm; sketch?: id; \
                         profiles?: [index]; side?: outside | inside | on; depth?: mm under the stock's top; stepover?: mm; peck?; tabs?: \
                         count; tab_width?; tab_height?; suppressed?; library_tool?: number (copy the library's tool); tool_shape?: flat_end_mill | \
                         ball_end_mill | drill; tool_name?; clearance_height?, retract_height?, top_height?, bottom_height?: {from: stock_top | \
                         stock_bottom | model_top | model_bottom | sketch | origin | retract | default, offset: mm}; cycle?: drill | chip_break | \
                         dwell | tap | bore (drill); hole_diameter?: mm (drill: every hole of that size in the model, see cam.holes); dwell?: s; pitch?: mm (tap, thread, bore's helix); left_hand?; external? (thread); boss? (circular); \
                         side?: center | left | right (trace), outside | inside (chamfer); width?, tip_offset?: mm (chamfer) → operation: id";

const SETUP_PARAMS: &str = "name?; bodies?: [name] (default every shown body); stock_mode?: relative_box | fixed_box | cylinder | tube | \
                            from_solid; stock_side?, stock_top?, stock_bottom?: mm added to the model's box (stock_top: the room over the \
                            model in every mode); stock_size?: [x, y, z] mm (fixed box); stock_diameter?, stock_inner_diameter?, stock_height?: \
                            mm (cylinder, tube; 0: fitted); stock_body?: name (from solid); origin_on?: stock | model | point; origin?: \
                            top_front_left | top_front | top_front_right | top_left | top_center | top_right | top_back_left | top_back | \
                            top_back_right, or bottom_…; origin_point?: [x, y, z]; origin_body?; orientation_z?, orientation_x?: +x | -x | +y \
                            | -y | +z | -z; dialect?: a post-processor id; program?; comment?; work_offset?: 0-6; inches?; clearance?, \
                            retract?: mm over the stock → setup: id";

pub static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("cam.setup.new", "New Setup", crate::checked!("cam.setup.new", setup_new))
        .at(MILLING, "SETUP")
        .icon("cam_setup")
        .contract(&SETUP)
        .params(SETUP_PARAMS),
    // Fusion's Create NC Program opens the same NC Program window as Post Process; called on its
    // own it posts as cam.post does.
    CommandSpec::new("cam.nc_program.new", "Create NC Program", crate::checked!("cam.nc_program.new", post))
        .at(MILLING, "SETUP")
        .icon("cam_nc_program")
        .contract(&POST)
        .noundo()
        .read_only()
        .params("as cam.post"),
    CommandSpec::new("cam.setup.edit", "Edit Setup", crate::checked!("cam.setup.edit", setup_edit))
        .icon("cam_setup")
        .contract(&SETUP)
        .params("setup: id; and any of cam.setup.new's parameters → setup: id"),
    CommandSpec::new("cam.setup.preview", "Preview Setup", crate::checked!("cam.setup.preview", setup_preview))
        .icon("cam_setup")
        .contract(&SETUP)
        .noundo()
        .read_only()
        .params(
            "setup?: id (start from it; none: a new setup's defaults); and any of cam.setup.new's parameters, not saved → stock: {mode, \
             size: [x, y, z] (work mm), min, max (world mm), outline, faces: [[[x,y,z]]] (world lines and shaded faces)}, model: {size}, origin: [x,y,z] (world), axes: \
             [x, y, z] (world directions of the work axes)",
        ),
    CommandSpec::new("cam.tools", "Tool Library", crate::checked!("cam.tools", tools_list))
        .at(MILLING, "MANAGE")
        .icon("cam_tool_library")
        .contract(&NONE)
        .noundo()
        .read_only()
        .params("→ tools: [{number, name, label, shape, diameter, flute_length, flutes, spindle_rpm, feed, plunge_feed}]"),
    CommandSpec::new("cam.tool.new", "New Tool", crate::checked!("cam.tool.new", tool_new))
        .icon("cam_tool_library")
        .contract(&TOOL)
        .params("number?; name?; shape?: flat_end_mill | ball_end_mill | drill; diameter?: mm (default 6); flute_length?; flutes?; rpm?; feed?, plunge_feed?: mm/min → number"),
    CommandSpec::new("cam.tool.edit", "Edit Tool", crate::checked!("cam.tool.edit", tool_edit))
        .icon("cam_tool_library")
        .contract(&TOOL)
        .params("number; new_number?; and any of cam.tool.new's parameters → number"),
    CommandSpec::new("cam.tool.delete", "Delete Tool", crate::checked!("cam.tool.delete", tool_delete))
        .icon("delete")
        .contract(&TOOL_REF)
        .params("number → deleted: number"),
    CommandSpec::new("cam.tool.starter", "Add Router Starter Tools", crate::checked!("cam.tool.starter", tool_starter))
        .icon("cam_tool_library")
        .contract(&NONE)
        .params("→ added: [number] (the starter set's tools whose numbers the library doesn't use yet)"),
    CommandSpec::new("cam.tool.import", "Import Tool Library", crate::checked!("cam.tool.import", tool_import))
        .icon("cam_tool_library")
        .contract(&TOOL_FILE)
        .params("path: a JSON file of {tools: [...]} (a library exported from another design) → added, replaced: [number]"),
    CommandSpec::new("cam.tool.export", "Export Tool Library", crate::checked!("cam.tool.export", tool_export))
        .icon("cam_tool_library")
        .contract(&TOOL_FILE)
        .noundo()
        .read_only()
        .params("path: the JSON file to write → path, tools: count"),
    CommandSpec::new("cam.tool.put", "Save Tool", crate::checked!("cam.tool.put", tool_put))
        .icon("cam_tool_library")
        .contract(&PUT)
        .params("tool: a whole tool (see the schema); replace?: the number of the tool it replaces → number"),
    CommandSpec::new("cam.tool.from_library", "Copy Tools to the Design", crate::checked!("cam.tool.from_library", tool_from_library))
        .icon("cam_tool_library")
        .contract(&COPY)
        .params("library: a library on this computer; numbers?: [number] (none: all) → copied: [number] (a tool replaces the design's with its number)"),
    CommandSpec::new("cam.library.list", "Tool Libraries", crate::checked!("cam.library.list", library_list))
        .icon("cam_tool_library")
        .contract(&NONE)
        .noundo()
        .read_only()
        .params("→ libraries: [{name, tools: count}] (on this computer, shared by every design), folder"),
    CommandSpec::new("cam.library.tools", "Library Tools", crate::checked!("cam.library.tools", library_tools))
        .icon("cam_tool_library")
        .contract(&LIBRARY)
        .noundo()
        .read_only()
        .params("library → tools: [tool]"),
    CommandSpec::new("cam.library.new", "New Tool Library", crate::checked!("cam.library.new", library_new))
        .icon("cam_tool_library")
        .contract(&LIBRARY)
        .noundo()
        .params("library: its name (letters, digits, spaces, - and _) → library"),
    CommandSpec::new("cam.library.put", "Save Library Tool", crate::checked!("cam.library.put", library_put))
        .icon("cam_tool_library")
        .contract(&PUT)
        .noundo()
        .params("library; tool: a whole tool; replace?: the number of the tool it replaces → number"),
    CommandSpec::new("cam.library.delete_tool", "Delete Library Tool", crate::checked!("cam.library.delete_tool", library_delete_tool))
        .icon("delete")
        .contract(&LIBRARY_TOOL)
        .noundo()
        .params("library, number → deleted: number"),
    CommandSpec::new("cam.library.from_document", "Copy Design Tools to a Library", crate::checked!("cam.library.from_document", library_from_document))
        .icon("cam_tool_library")
        .contract(&COPY)
        .noundo()
        .params("library; numbers?: [number] (none: all the design's tools) → copied: [number]"),
    CommandSpec::new("cam.setup.duplicate", "Duplicate Setup", crate::checked!("cam.setup.duplicate", setup_duplicate))
        .icon("copy")
        .contract(&SETUP_REF)
        .params("setup?: id → setup: id (the copy, with copies of its operations)"),
    CommandSpec::new("cam.setup.delete", "Delete Setup", crate::checked!("cam.setup.delete", setup_delete))
        .icon("delete")
        .contract(&SETUP_REF)
        .params("setup?: id → deleted: id"),
    CommandSpec::new("cam.2d.face", "Face", crate::checked!("cam.2d.face", face_new))
        .at(MILLING, "2D")
        .icon("cam_face")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.contour", "2D Contour", crate::checked!("cam.2d.contour", contour_new))
        .at(MILLING, "2D")
        .icon("cam_2d_contour")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.pocket", "2D Offset Roughing (Pocket)", crate::checked!("cam.2d.pocket", pocket_new))
        .at(MILLING, "2D")
        .icon("cam_2d_pocket")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.adaptive", "2D Adaptive Roughing", crate::checked!("cam.2d.adaptive", adaptive_new))
        .at(MILLING, "2D")
        .icon("cam_2d_adaptive")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.slot", "Slot", crate::checked!("cam.2d.slot", slot_new))
        .at(MILLING, "2D")
        .icon("cam_slot")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.trace", "Trace", crate::checked!("cam.2d.trace", trace_new))
        .at(MILLING, "2D")
        .icon("cam_trace")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.thread", "Thread", crate::checked!("cam.2d.thread", thread_new))
        .at(MILLING, "2D")
        .icon("cam_thread")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.bore", "Bore", crate::checked!("cam.2d.bore", bore_new))
        .at(MILLING, "2D")
        .icon("cam_bore")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.circular", "Circular", crate::checked!("cam.2d.circular", circular_new))
        .at(MILLING, "2D")
        .icon("cam_circular")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.engrave", "Engrave", crate::checked!("cam.2d.engrave", engrave_new))
        .at(MILLING, "2D")
        .icon("cam_engrave")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.2d.chamfer", "2D Chamfer", crate::checked!("cam.2d.chamfer", chamfer_new))
        .at(MILLING, "2D")
        .icon("cam_2d_chamfer")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.3d.adaptive", "3D Adaptive Clearing", crate::checked!("cam.3d.adaptive", adaptive3d_new))
        .at(MILLING, "3D")
        .icon("cam_3d_adaptive")
        .contract(&OPERATION)
        .params(SURFACE_PARAMS),
    CommandSpec::new("cam.3d.pocket", "3D Pocket Clearing", crate::checked!("cam.3d.pocket", pocket3d_new))
        .at(MILLING, "3D")
        .icon("cam_3d_pocket")
        .contract(&OPERATION)
        .params(SURFACE_PARAMS),
    CommandSpec::new("cam.3d.steep_shallow", "Steep and Shallow", crate::checked!("cam.3d.steep_shallow", steep_shallow_new))
        .at(MILLING, "3D")
        .icon("cam_steep_shallow")
        .contract(&OPERATION)
        .params(SURFACE_PARAMS),
    CommandSpec::new("cam.3d.parallel", "Parallel", crate::checked!("cam.3d.parallel", parallel_new))
        .at(MILLING, "3D")
        .icon("cam_parallel")
        .contract(&OPERATION)
        .params(SURFACE_PARAMS),
    CommandSpec::new("cam.3d.contour", "3D Contour", crate::checked!("cam.3d.contour", contour3d_new))
        .at(MILLING, "3D")
        .icon("cam_3d_contour")
        .contract(&OPERATION)
        .params(SURFACE_PARAMS),
    CommandSpec::new("cam.3d.horizontal", "Horizontal", crate::checked!("cam.3d.horizontal", horizontal_new))
        .at(MILLING, "3D")
        .icon("cam_horizontal")
        .contract(&OPERATION)
        .params(SURFACE_PARAMS),
    CommandSpec::new("cam.3d.spiral", "Spiral", crate::checked!("cam.3d.spiral", spiral_new))
        .at(MILLING, "3D")
        .icon("cam_spiral")
        .contract(&OPERATION)
        .params(SURFACE_PARAMS),
    CommandSpec::new("cam.3d.radial", "Radial", crate::checked!("cam.3d.radial", radial_new))
        .at(MILLING, "3D")
        .icon("cam_radial")
        .contract(&OPERATION)
        .params(SURFACE_PARAMS),
    CommandSpec::new("cam.drill", "Drill", crate::checked!("cam.drill", drill_new))
        .at(MILLING, "DRILLING")
        .icon("cam_drill")
        .contract(&OPERATION)
        .params(OP_PARAMS),
    CommandSpec::new("cam.chain.loop", "Closed Chain", crate::checked!("cam.chain.loop", chain_loop))
        .icon("chain")
        .contract(&CHAIN_LOOP)
        .noundo()
        .read_only()
        .params(
            "body: name, edge: index, setup?: id → edges: [{index, mid: [x,y,z]}] (the closed chain one picked edge stands for: \
             the loop round a flat face holding it, else the edges level with it joined end to end; the picked edge first)",
        ),
    CommandSpec::new("cam.posts", "Post Library", crate::checked!("cam.posts", posts_list))
        .at(MILLING, "MANAGE")
        .icon("cam_post_library")
        .contract(&SETUP_REF)
        .noundo()
        .read_only()
        .params("→ posts: [{id, label, extension, arcs, tool_length_offset}] (the post processors; the window sets each one's defaults)"),
    CommandSpec::new("cam.drill.recognize", "Hole Recognition", crate::checked!("cam.drill.recognize", hole_recognition))
        .at(MILLING, "DRILLING")
        .icon("cam_hole_recognition")
        .contract(&HOLES)
        .params(
            "setup?: id → setup, operations: [{operation: id, diameter, count}] (a Drill for each size of hole in the setup's \
             model, every hole of that size, as deep as the deepest)",
        ),
    CommandSpec::new("cam.operation.heights", "Operation Heights", crate::checked!("cam.operation.heights", operation_heights))
        .icon("cam_2d_contour")
        .contract(&OPERATION)
        .noundo()
        .read_only()
        .params(
            "operation?: id (an edit), or kind: face|contour|pocket|adaptive|drill (a new one); and any of the operation's parameters, not \
             saved → heights: [{name: clearance|retract|feed|top|bottom, z (work mm), corners: [[x,y,z]] (world, its plane over the stock)}]",
        ),
    CommandSpec::new("cam.operation.chains", "Operation Chains", crate::checked!("cam.operation.chains", operation_chains))
        .icon("cam_2d_contour")
        .contract(&OPERATION)
        .noundo()
        .read_only()
        .params(
            "operation?: id (an edit), or kind: face|contour|pocket|adaptive|drill (a new one); and any of the operation's parameters, not \
             saved → chains: [{index, loops: [{points: [[x,y,z]] (world, at the bottom height), closed, arrow: {at, dir} (the way the tool \
             runs)}]}]",
        ),
    CommandSpec::new("cam.operation.edit", "Edit Operation", crate::checked!("cam.operation.edit", operation_edit))
        .icon("edit")
        .contract(&OPERATION)
        .params("operation: id; and any of the operation's parameters → operation: id"),
    CommandSpec::new("cam.operation.duplicate", "Duplicate Operation", crate::checked!("cam.operation.duplicate", operation_duplicate))
        .icon("copy")
        .contract(&OPERATION_REF)
        .params("operation: id → operation: id (the copy, right after it), setup: id"),
    CommandSpec::new("cam.operation.delete", "Delete Operation", crate::checked!("cam.operation.delete", operation_delete))
        .icon("delete")
        .contract(&OPERATION_REF)
        .params("operation: id → deleted: id"),
    CommandSpec::new("cam.generate", "Generate", crate::checked!("cam.generate", generate))
        .at(MILLING, "ACTIONS")
        .icon("cam_generate")
        .contract(&SETUP_REF)
        .noundo()
        .read_only()
        .params(
            "setup?: id → setup, stock: {min, max} (world mm), origin: [x,y,z] (world), operations: [{id, name, ok, error?, moves, \
             cut_length (mm), time (s), points: [[x,y,z]] in work coordinates, rapid: [bool] (whether the move to each point is a rapid)}]",
        ),
    CommandSpec::new("cam.simulate", "Simulate", crate::checked!("cam.simulate", simulate))
        .at(MILLING, "ACTIONS")
        .icon("cam_simulate")
        .contract(&SIMULATE)
        .noundo()
        .read_only()
        .params(
            "setup?: id (default the last, or operation's), operation?: id (only it) → setup, origin, axes (the work frame in the world), stock: {min, max} (work mm), seconds, \
             operations: [{id, name, ok, error?, tool (its shape, diameter, flute_length, length), moves: [toolpath moves, work mm], \
             times: [seconds at the end of each move, from the program's start], axes?: [x, y, z] (the world directions of an operation's own \
             work axes, when it has a tool orientation: the tool runs along its Z)}]",
        ),
    CommandSpec::new("cam.machining_time", "Machining Time", crate::checked!("cam.machining_time", machining_time))
        .at(MILLING, "ACTIONS")
        .icon("cam_machining_time")
        .contract(&SETUP_REF)
        .noundo()
        .read_only()
        .params("setup?: id → seconds, operations: [{id, name, seconds}]"),
    CommandSpec::new("cam.holes", "Find Holes", crate::checked!("cam.holes", holes_found))
        .icon("cam_hole_recognition")
        .contract(&HOLES)
        .noundo()
        .read_only()
        .params(
            "setup?: id → holes: [{center: [x, y] work mm, diameter, top, bottom, depth (below the stock's top), through, steps}], \
             groups: [{diameter, count, deepest}] (for cam.drill's hole_diameter)",
        ),
    CommandSpec::new("cam.pattern.new", "New Pattern", crate::checked!("cam.pattern.new", pattern_new))
        .at(MILLING, "SETUP")
        .icon("cam_pattern")
        .contract(&PATTERN)
        .params(
            "setup?: id; operations: [id] (cut again at each copy); name?; kind?: linear|grid; direction?: [x, y] (work XY, default [1, 0]); \
             count?: copies along it, the operations as they are counted (default 2); spacing: mm; direction2?, count2?, spacing2? (a grid's \
             other way, default [0, 1]); order?: by_operation|preserve_order|by_tool; skipped?: [copy number]; work_offsets?: a work \
             offset per copy (G55, G56 …) → setup, pattern: its index, copies",
        ),
    CommandSpec::new("cam.pattern.delete", "Delete Pattern", crate::checked!("cam.pattern.delete", pattern_delete))
        .icon("delete")
        .contract(&SETUP_ITEM)
        .params("setup?: id; index: the pattern's place in the setup's list → setup, deleted: its name"),
    CommandSpec::new("cam.manual_nc", "Manual NC", crate::checked!("cam.manual_nc", manual_nc))
        .at(MILLING, "SETUP")
        .icon("cam_manual_nc")
        .contract(&MANUAL)
        .params(
            "setup?: id; name?; code: the G-code lines, written as they are with the spindle and coolant off; before?: operation id \
             (none: the program's end) → setup, manual: its index",
        ),
    CommandSpec::new("cam.manual_nc.delete", "Delete Manual NC", crate::checked!("cam.manual_nc.delete", manual_nc_delete))
        .icon("delete")
        .contract(&SETUP_ITEM)
        .params("setup?: id; index: the block's place in the setup's list → setup, deleted: its name"),
    CommandSpec::new("cam.sort_by_tool", "Sort by Tool", crate::checked!("cam.sort_by_tool", sort_by_tool))
        .icon("cam_tool_library")
        .contract(&SETUP_REF)
        .params(
            "setup?: id → order: [operation id], tool_changes, tool_changes_before (never one moved ahead of an earlier one cutting \
             where it cuts or with its tool; a pattern's operations move together; one with manual NC before it stays put)",
        ),
    CommandSpec::new("cam.setup_sheet", "Setup Sheet", crate::checked!("cam.setup_sheet", setup_sheet))
        .at(MILLING, "ACTIONS")
        .icon("cam_setup_sheet")
        .contract(&SHEET)
        .noundo()
        .read_only()
        .params(
            "setup?: id; path?: the HTML file to write → html, path?, tools: count, operations: count, seconds (the setup's machining time)",
        ),
    CommandSpec::new("cam.post", "Post Process", crate::checked!("cam.post", post))
        .at(MILLING, "ACTIONS")
        .icon("cam_post")
        .contract(&POST)
        .noundo()
        .read_only()
        .params(
            "setup?: id; path?: the file to write; dialect?: another post than the setup's; operations?: [id] (the ones to post); \
             settings?: {units?, arcs?, arc_tolerance?, line_numbers?, comments?, tool_length_offset?, canned_cycles?, probe_work_zero?} \
             (this run's, over the setup's); program?: name/number; comment? → gcode, lines, path?",
        ),
];

// --- setups -----------------------------------------------------------------------------------

fn setup_new(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup.new";
    let request: SetupParams = crate::schema::read(CMD, p)?;
    if s.doc.cam.setups.len() >= MAX_SETUPS {
        return Err(bad(CMD, "too many setups"));
    }
    let id = s.doc_mut().allocate_id()?;
    let name = request.name.clone().unwrap_or_else(|| format!("Setup{}", s.doc.cam.setups.len() + 1));
    let mut setup = CamSetup::new(id, name);
    apply_setup(s, CMD, &mut setup, &request)?;
    s.doc_mut().cam.setups.push(setup);
    Ok(json!({ "setup": id }))
}

fn setup_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup.edit";
    let request: SetupParams = crate::schema::read(CMD, p)?;
    let id = request.setup.ok_or_else(|| bad(CMD, "`setup` is required"))?;
    let mut setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    apply_setup(s, CMD, &mut setup, &request)?;
    if let Some(slot) = s.doc_mut().cam.setup_mut(id) {
        *slot = setup;
    }
    Ok(json!({ "setup": id }))
}

fn setup_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup.delete";
    let request: SetupRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, request.setup)?;
    s.doc_mut().cam.setups.retain(|x| x.id != id);
    Ok(json!({ "deleted": id }))
}

fn apply_setup(s: &Session, cmd: &str, setup: &mut CamSetup, r: &SetupParams) -> Result<()> {
    if let Some(name) = &r.name {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return Err(bad(cmd, "`name` must be 1 to 120 characters"));
        }
        setup.name = name.to_string();
    }
    if let Some(bodies) = &r.bodies {
        if bodies.len() > 10_000 {
            return Err(bad(cmd, "too many bodies"));
        }
        setup.bodies = bodies.clone();
    }
    for (value, slot, what) in [
        (r.stock_side, &mut setup.stock.side, "stock_side"),
        (r.stock_top, &mut setup.stock.top, "stock_top"),
        (r.stock_bottom, &mut setup.stock.bottom, "stock_bottom"),
    ] {
        if let Some(v) = value {
            *slot = length(cmd, what, v, 0.0, 10_000.0)?;
        }
    }
    if let Some(origin) = &r.origin {
        setup.origin = StockPoint::from_id(origin).ok_or_else(|| bad(cmd, format!("`origin` must be one of {}", origins())))?;
    }
    if let Some(on) = &r.origin_on {
        setup.origin_on = match on.as_str() {
            "stock" => OriginOn::Stock,
            "model" => OriginOn::Model,
            "point" => OriginOn::Point,
            "model_origin" => OriginOn::ModelOrigin,
            _ => return Err(bad(cmd, "`origin_on` must be stock, model, point or model_origin")),
        };
    }
    if let Some(p) = r.origin_point {
        if p.iter().any(|v| !v.is_finite() || v.abs() > 1e7) {
            return Err(bad(cmd, "`origin_point` must be three numbers"));
        }
        setup.origin_point = Some(CamPoint { body: r.origin_body.clone().unwrap_or_default(), point: p });
    }
    if let Some(v) = &r.origin_pick {
        setup.origin_pick = if v.as_object().is_some_and(serde_json::Map::is_empty) {
            None
        } else {
            let st = s.world_state()?;
            let g = super::construct::geo_in(s, Some(v), cmd, "origin_pick", &st)?;
            picked_origin(s, cmd, &g)?;
            Some(g)
        };
    }
    if setup.origin_on == OriginOn::Point && setup.origin_point.is_none() && setup.origin_pick.is_none() {
        return Err(bad(cmd, "`origin_on` point needs `origin_point`: pick a vertex of the model"));
    }
    for (value, slot, what) in
        [(&r.orientation_z, &mut setup.orientation.z, "orientation_z"), (&r.orientation_x, &mut setup.orientation.x, "orientation_x")]
    {
        if let Some(id) = value {
            *slot = AxisDir::from_id(id).ok_or_else(|| bad(cmd, format!("`{what}` must be +x, -x, +y, -y, +z or -z")))?;
        }
    }
    if setup.orientation.axes().is_none() {
        return Err(bad(cmd, "`orientation_x` must not be along `orientation_z`"));
    }
    apply_wcs(s, cmd, setup, r)?;
    apply_stock(s, cmd, setup, r)?;
    if let Some(fixtures) = &r.fixtures {
        if fixtures.len() > 10_000 {
            return Err(bad(cmd, "too many fixtures"));
        }
        setup.fixtures = fixtures.clone();
    }
    if let Some(v) = r.fixture_radial {
        setup.fixture_radial = length(cmd, "fixture_radial", v, 0.0, 1000.0)?;
    }
    if let Some(v) = r.fixture_axial {
        setup.fixture_axial = length(cmd, "fixture_axial", v, 0.0, 1000.0)?;
    }
    if let Some(dialect) = &r.dialect {
        if cam::dialect(dialect).is_none() {
            return Err(bad(cmd, format!("`dialect` must be one of {}", dialect_ids().join(", "))));
        }
        setup.dialect = dialect.clone();
    }
    if let Some(program) = &r.program {
        let program = program.trim();
        if program.is_empty() || program.chars().count() > 60 {
            return Err(bad(cmd, "`program` must be 1 to 60 characters"));
        }
        setup.program.number = program.to_string();
    }
    if let Some(comment) = &r.comment {
        if comment.chars().count() > 200 {
            return Err(bad(cmd, "`comment` must be at most 200 characters"));
        }
        setup.program.comment = comment.clone();
    }
    if let Some(offset) = r.work_offset {
        if offset > 6 {
            return Err(bad(cmd, "`work_offset` must be 0 to 6 (G54 to G59)"));
        }
        setup.program.work_offset = offset.max(1);
    }
    if let Some(n) = r.work_offsets {
        setup.program.work_offsets = n.max(1);
    }
    if let Some(v) = r.by_operation {
        setup.program.by_operation = v;
    }
    if u16::from(setup.program.work_offset) + u16::from(setup.program.work_offsets) > 7 {
        return Err(bad(cmd, "`work_offsets` runs past G59: at most 7 - `work_offset` offsets"));
    }
    if let Some(over) = &r.post_settings {
        setup.post = post_over(cmd, "post_settings", &setup.post, over)?;
    }
    // The machine's rotary axes (3+2 indexed machining, `cam_multiaxis`).
    if let Some(v) = &r.kinematics {
        setup.kinematics = super::cam_multiaxis::kinematics(cmd, v)?;
    }
    if let Some(inches) = r.inches {
        setup.post.units = if inches { cam::Units::Inches } else { cam::Units::Millimetres };
    }
    if let Some(v) = r.clearance {
        setup.clearance = length(cmd, "clearance", v, 0.1, 1000.0)?;
    }
    if let Some(v) = r.retract {
        setup.retract = length(cmd, "retract", v, 0.0, 1000.0)?;
    }
    if setup.retract > setup.clearance {
        return Err(bad(cmd, "`retract` must not be above `clearance`"));
    }
    Ok(())
}

/// A pick for an axis (`{face|edge: [x, y, z]}`, `{axis: name}` or as saved); `{}`: none.
pub(super) fn axis_pick(s: &Session, cmd: &str, what: &str, v: &Value) -> Result<Option<GeoRef>> {
    if v.as_object().is_some_and(serde_json::Map::is_empty) {
        return Ok(None);
    }
    let st = s.world_state()?;
    let g = super::construct::geo_in(s, Some(v), cmd, what, &st)?;
    pick_direction(s, cmd, what, &g)?;
    Ok(Some(g))
}

fn apply_wcs(s: &Session, cmd: &str, setup: &mut CamSetup, r: &SetupParams) -> Result<()> {
    if let Some(mode) = &r.wcs_mode {
        let mode = WcsMode::from_id(mode).ok_or_else(|| bad(cmd, "`wcs_mode` must be model, z_x, z_y, x_y or coordinate_system"))?;
        setup.wcs.get_or_insert_with(Default::default).mode = mode;
    }
    let touches = r.wcs_first.is_some() || r.wcs_second.is_some() || r.wcs_flip_first.is_some() || r.wcs_flip_second.is_some();
    if touches || r.wcs_placement.is_some() {
        let wcs = setup.wcs.get_or_insert_with(Default::default);
        if let Some(v) = &r.wcs_first {
            wcs.first = axis_pick(s, cmd, "wcs_first", v)?;
        }
        if let Some(v) = &r.wcs_second {
            wcs.second = axis_pick(s, cmd, "wcs_second", v)?;
        }
        if let Some(v) = r.wcs_flip_first {
            wcs.flip_first = v;
        }
        if let Some(v) = r.wcs_flip_second {
            wcs.flip_second = v;
        }
        if let Some(path) = &r.wcs_placement {
            if path.len() > 64 {
                return Err(bad(cmd, "`wcs_placement` is too deep"));
            }
            wcs.placement = path.clone();
        }
    }
    // The model's axes keep nothing picked.
    if setup.wcs.as_ref().is_some_and(|w| w.mode == WcsMode::Model) {
        setup.wcs = None;
    }
    work_axes(s, cmd, setup).map(|_| ())
}

fn apply_stock(s: &Session, cmd: &str, setup: &mut CamSetup, r: &SetupParams) -> Result<()> {
    let stock = &mut setup.stock;
    if let Some(mode) = &r.stock_mode {
        stock.mode = StockMode::from_id(mode).ok_or_else(|| {
            let ids: Vec<&str> = StockMode::ALL.iter().map(|m| m.id()).collect();
            bad(cmd, format!("`stock_mode` must be one of {}", ids.join(", ")))
        })?;
    }
    if let Some(mode) = &r.stock_offset_mode {
        stock.offset_mode = match mode.as_str() {
            "sides_and_top_bottom" => StockOffsetMode::SidesAndTopBottom,
            "top_bottom" => StockOffsetMode::TopBottom,
            "none" => StockOffsetMode::None,
            _ => return Err(bad(cmd, "`stock_offset_mode` must be sides_and_top_bottom, top_bottom or none")),
        };
    }
    if let Some(v) = r.stock_round_up {
        stock.round_up = length(cmd, "stock_round_up", v, 0.0, 10_000.0)?;
    }
    if let Some(at) = &r.stock_position {
        let offsets = r.stock_position_offset.unwrap_or_default();
        let mut out = [StockPosition::Centre; 3];
        for k in 0..3 {
            let o = length(cmd, "stock_position_offset", offsets[k], -100_000.0, 100_000.0)?;
            out[k] = match at[k].as_str() {
                "centre" | "center" => StockPosition::Centre,
                "low" => StockPosition::Low(o),
                "high" => StockPosition::High(o),
                _ => return Err(bad(cmd, "`stock_position` must be centre, low or high for each axis")),
            };
        }
        stock.position = Some(out);
    }
    if let Some(v) = r.stock_ground {
        stock.ground = v;
    }
    if let Some(v) = &r.stock_axis {
        stock.axis = axis_pick(s, cmd, "stock_axis", v)?;
    }
    if let Some(m) = &r.stock_material {
        if m.chars().count() > 120 {
            return Err(bad(cmd, "`stock_material` must be at most 120 characters"));
        }
        stock.material = m.trim().to_string();
    }
    if let Some(size) = r.stock_size {
        let mut out = [0.0; 3];
        for (k, v) in size.into_iter().enumerate() {
            out[k] = length(cmd, "stock_size", v, 0.01, 100_000.0)?;
        }
        stock.size = Some(out);
    }
    // 0 for a diameter or a height: fitted to the model.
    let fitted = |what: &str, v: f64| -> Result<Option<f64>> { if v == 0.0 { Ok(None) } else { length(cmd, what, v, 0.01, 100_000.0).map(Some) } };
    if let Some(v) = r.stock_diameter {
        stock.diameter = fitted("stock_diameter", v)?;
    }
    if let Some(v) = r.stock_inner_diameter {
        stock.inner_diameter = fitted("stock_inner_diameter", v)?;
    }
    if let Some(v) = r.stock_height {
        stock.height = fitted("stock_height", v)?;
    }
    if let Some(body) = &r.stock_body {
        if body.chars().count() > 500 {
            return Err(bad(cmd, "`stock_body` is too long"));
        }
        stock.body = body.clone();
    }
    match stock.mode {
        StockMode::FixedBox if stock.size.is_none() => Err(bad(cmd, "a fixed box needs `stock_size`: [x, y, z]")),
        m if m.from_body() && stock.body.is_empty() => Err(bad(cmd, "stock from a solid needs `stock_body`")),
        m if m.is_tube() && stock.inner_diameter.is_none() => Err(bad(cmd, "a tube needs `stock_inner_diameter`")),
        StockMode::Tube if matches!((stock.inner_diameter, stock.diameter), (Some(i), Some(o)) if i >= o) => {
            Err(bad(cmd, "a tube's hole must be smaller than its outside"))
        }
        _ => Ok(()),
    }
}

fn setup_preview(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup.preview";
    let request: SetupParams = crate::schema::read(CMD, p)?;
    let mut setup = match request.setup {
        Some(id) => s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?,
        None => CamSetup::new(0, "Setup".into()),
    };
    apply_setup(s, CMD, &mut setup, &request)?;
    let frame = frame(s, CMD, &setup)?;
    let size = |b: &([f64; 3], [f64; 3])| -> [f64; 3] { std::array::from_fn(|k| b.1[k] - b.0[k]) };
    let (min, max) = frame.world_stock_box();
    // A round stock's (and the model's) diameter across its axis and length along it.
    let axis = frame.round.map_or(2, |r| r.axis);
    let (i, j) = Round::across(axis);
    let (mlo, mhi) = frame.model;
    let round =
        frame.round.map(|r| json!({ "diameter": 2.0 * r.r, "inner": r.inner.map(|v| 2.0 * v), "length": frame.stock.1[axis] - frame.stock.0[axis] }));
    // The 18 points a box origin can sit on, in the model (StockPoint::ALL's order): what the
    // view draws to be clicked.
    let points = |(lo, hi): ([f64; 3], [f64; 3])| -> Vec<[f64; 3]> { StockPoint::ALL.iter().map(|p| frame.to_world(p.on(lo, hi))).collect() };
    Ok(json!({
        "stock_points": points(frame.stock),
        "model_points": points(frame.model),
        "stock": {
            "mode": setup.stock.mode,
            "round": round,
            "size": size(&frame.stock),
            "min": min,
            "max": max,
            "outline": frame.stock_outline(),
            "faces": frame.stock_faces(),
        },
        "model": { "size": size(&frame.model), "diameter": cam::plane::length(mhi[i] - mlo[i], mhi[j] - mlo[j]), "length": mhi[axis] - mlo[axis] },
        "origin": frame.origin,
        "axes": frame.axes,
    }))
}

// --- the tool library --------------------------------------------------------------------------

fn tools_list(s: &mut Session, _p: &Value) -> Result<Value> {
    let tools: Vec<Value> = s
        .doc
        .cam
        .tools
        .iter()
        .map(|t| {
            let mut v = serde_json::to_value(t).unwrap_or(Value::Null);
            v["label"] = json!(t.label());
            v
        })
        .collect();
    Ok(json!({ "tools": tools }))
}

fn tool_shape(cmd: &str, id: &str) -> Result<CamToolShape> {
    CamToolShape::from_id(id).ok_or_else(|| bad(cmd, "the tool shape must be flat_end_mill, ball_end_mill, bull_nose, v_bit, drill or tapered_mill"))
}

/// Refuses a tool whose numbers can't be cut with (a library tool comes whole, from a dialog or
/// a file).
fn check_tool(cmd: &str, t: &CamTool) -> Result<()> {
    tool_number(cmd, t.number)?;
    let n = t.number;
    let positive = |v: f64, max: f64| v.is_finite() && v > 0.0 && v <= max;
    if !positive(t.diameter, 500.0) || !positive(t.flute_length, 1000.0) || t.flutes == 0 || t.flutes > 50 {
        return Err(bad(cmd, format!("tool {n}: the diameter, flute length or flutes are out of range")));
    }
    if !positive(t.spindle_rpm, 200_000.0) || !positive(t.feed, 1_000_000.0) || !positive(t.plunge_feed, 1_000_000.0) {
        return Err(bad(cmd, format!("tool {n}: the spindle speed or a feed is out of range")));
    }
    let e = &t.extra;
    for (v, what) in [
        (e.corner_radius, "corner radius"),
        (e.shaft_diameter, "shaft diameter"),
        (e.overall_length, "overall length"),
        (e.length_below_holder, "length below the holder"),
        (e.shoulder_length, "shoulder length"),
        (e.ramp_feed, "ramp feed"),
        (e.lead_in_feed, "lead-in feed"),
        (e.lead_out_feed, "lead-out feed"),
        (e.transition_feed, "transition feed"),
        (e.ramp_spindle_speed, "ramp spindle speed"),
        (e.stepover, "stepover"),
        (e.stepdown, "stepdown"),
    ] {
        if v.is_some_and(|v| !positive(v, 1_000_000.0)) {
            return Err(bad(cmd, format!("tool {n}: the {what} must be more than zero")));
        }
    }
    if e.corner_radius.is_some_and(|r| r > t.diameter / 2.0) {
        return Err(bad(cmd, format!("tool {n}: the corner radius is more than half the diameter")));
    }
    if e.tip_angle.is_some_and(|a| !(a.is_finite() && a > 0.0 && a < 180.0)) || e.ramp_angle.is_some_and(|a| !(a.is_finite() && a > 0.0 && a < 90.0))
    {
        return Err(bad(cmd, format!("tool {n}: an angle is out of range")));
    }
    if e.tip_diameter.is_some_and(|d| !(d.is_finite() && d >= 0.0 && d < t.diameter)) {
        return Err(bad(cmd, format!("tool {n}: the tip diameter must be under the tool's diameter")));
    }
    if [&t.name, &e.vendor, &e.product_id, &e.comment].iter().any(|s| s.chars().count() > 200) {
        return Err(bad(cmd, format!("tool {n}: a name, vendor, product id or comment is longer than 200 characters")));
    }
    if e.presets.len() > 100 {
        return Err(bad(cmd, format!("tool {n}: at most 100 presets")));
    }
    for p in &e.presets {
        let what = format!("tool {n}, preset {}", p.name);
        if p.name.trim().is_empty() || p.name.chars().count() > 120 {
            return Err(bad(cmd, format!("tool {n}: a preset needs a name of at most 120 characters")));
        }
        if !positive(p.spindle_rpm, 200_000.0) || !positive(p.feed, 1_000_000.0) || !positive(p.plunge_feed, 1_000_000.0) {
            return Err(bad(cmd, format!("{what}: the spindle speed or a feed is out of range")));
        }
        let more = [p.ramp_feed, p.lead_in_feed, p.lead_out_feed, p.transition_feed, p.stepover, p.stepdown];
        if more.iter().flatten().any(|v| !positive(*v, 1_000_000.0)) || p.coolant.chars().count() > 40 {
            return Err(bad(cmd, format!("{what}: a feed, stepover or stepdown must be more than zero")));
        }
    }
    if let Some(h) = &e.holder
        && (!positive(h.diameter, 1000.0) || !positive(h.length, 2000.0) || h.name.chars().count() > 120)
    {
        return Err(bad(cmd, format!("tool {n}: the holder's diameter and length must be more than zero")));
    }
    Ok(())
}

fn tool_number(cmd: &str, n: u32) -> Result<u32> {
    if n == 0 || n > 9999 { Err(bad(cmd, "a tool number must be 1 to 9999")) } else { Ok(n) }
}

fn apply_tool(cmd: &str, tool: &mut CamTool, r: &ToolParams) -> Result<()> {
    if let Some(name) = &r.name {
        if name.chars().count() > 120 {
            return Err(bad(cmd, "`name` must be at most 120 characters"));
        }
        tool.name = name.trim().to_string();
    }
    if let Some(shape) = &r.shape {
        tool.shape = tool_shape(cmd, shape)?;
    }
    if let Some(v) = r.diameter {
        tool.diameter = length(cmd, "diameter", v, 0.05, 200.0)?;
    }
    if let Some(v) = r.flute_length {
        tool.flute_length = length(cmd, "flute_length", v, 0.1, 500.0)?;
    }
    if let Some(n) = r.flutes {
        if n == 0 || n > 20 {
            return Err(bad(cmd, "`flutes` must be 1 to 20"));
        }
        tool.flutes = n;
    }
    if let Some(v) = r.rpm {
        tool.spindle_rpm = length(cmd, "rpm", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = r.feed {
        tool.feed = length(cmd, "feed", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = r.plunge_feed {
        tool.plunge_feed = length(cmd, "plunge_feed", v, 1.0, 100_000.0)?;
    }
    Ok(())
}

fn tool_new(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.tool.new";
    let r: ToolParams = crate::schema::read(CMD, p)?;
    if s.doc.cam.tools.len() >= MAX_TOOLS {
        return Err(bad(CMD, "the tool library is full"));
    }
    let number = match r.number {
        Some(n) => tool_number(CMD, n)?,
        None => s.doc.cam.tools.iter().map(|t| t.number).max().unwrap_or(0) + 1,
    };
    if s.doc.cam.tool(number).is_some() {
        return Err(bad(CMD, format!("the library already has a tool {number}")));
    }
    let drill = r.shape.as_deref() == Some("drill");
    let diameter = length(CMD, "diameter", r.diameter.unwrap_or(6.0), 0.05, 200.0)?;
    let mut tool = if drill { CamTool::drill(number, diameter) } else { CamTool::end_mill(number, diameter) };
    apply_tool(CMD, &mut tool, &r)?;
    s.doc_mut().cam.put_tool(tool);
    Ok(json!({ "number": number }))
}

fn tool_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.tool.edit";
    let r: ToolParams = crate::schema::read(CMD, p)?;
    let number = r.number.ok_or_else(|| bad(CMD, "`number` is required"))?;
    let mut tool = s.doc.cam.tool(number).cloned().ok_or_else(|| bad(CMD, format!("no tool {number} in the library")))?;
    apply_tool(CMD, &mut tool, &r)?;
    if let Some(n) = r.new_number {
        let n = tool_number(CMD, n)?;
        if n != number && s.doc.cam.tool(n).is_some() {
            return Err(bad(CMD, format!("the library already has a tool {n}")));
        }
        tool.number = n;
    }
    let cam = &mut s.doc_mut().cam;
    cam.tools.retain(|t| t.number != number);
    let number = tool.number;
    cam.put_tool(tool);
    Ok(json!({ "number": number }))
}

fn tool_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.tool.delete";
    let r: ToolRef = crate::schema::read(CMD, p)?;
    if s.doc.cam.tool(r.number).is_none() {
        return Err(bad(CMD, format!("no tool {} in the library", r.number)));
    }
    s.doc_mut().cam.tools.retain(|t| t.number != r.number);
    Ok(json!({ "deleted": r.number }))
}

fn tool_starter(s: &mut Session, _p: &Value) -> Result<Value> {
    let mut added = Vec::new();
    for tool in CamTool::starter_set() {
        if s.doc.cam.tool(tool.number).is_none() {
            added.push(tool.number);
            s.doc_mut().cam.put_tool(tool);
        }
    }
    Ok(json!({ "added": added }))
}

/// The file a tool library is kept in.
#[derive(serde::Serialize, serde::Deserialize)]
struct LibraryFile {
    tools: Vec<CamTool>,
}

fn tool_import(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.tool.import";
    let r: ToolFile = crate::schema::read(CMD, p)?;
    let meta = std::fs::metadata(&r.path).map_err(|e| bad(CMD, format!("{}: {e}", r.path)))?;
    if meta.len() > 16 * 1024 * 1024 {
        return Err(bad(CMD, "the file is too large for a tool library"));
    }
    let text = std::fs::read_to_string(&r.path).map_err(|e| bad(CMD, format!("{}: {e}", r.path)))?;
    let file: LibraryFile = serde_json::from_str(&text).map_err(|e| bad(CMD, format!("{}: not a tool library: {e}", r.path)))?;
    if file.tools.len() > MAX_TOOLS {
        return Err(bad(CMD, "the file has too many tools"));
    }
    let (mut added, mut replaced) = (Vec::new(), Vec::new());
    for tool in file.tools {
        check_tool(CMD, &tool)?;
        if s.doc.cam.tool(tool.number).is_some() {
            replaced.push(tool.number)
        } else {
            added.push(tool.number)
        }
        s.doc_mut().cam.put_tool(tool);
    }
    if s.doc.cam.tools.len() > MAX_TOOLS {
        return Err(bad(CMD, "the tool library would be too large"));
    }
    Ok(json!({ "added": added, "replaced": replaced }))
}

fn tool_export(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.tool.export";
    let r: ToolFile = crate::schema::read(CMD, p)?;
    let file = LibraryFile { tools: s.doc.cam.tools.clone() };
    let text = serde_json::to_string_pretty(&file).map_err(|e| bad(CMD, e.to_string()))?;
    std::fs::write(&r.path, text).map_err(|e| bad(CMD, format!("{}: {e}", r.path)))?;
    Ok(json!({ "path": r.path, "tools": file.tools.len() }))
}

// --- tool libraries on this computer ------------------------------------------------------------

/// Where this computer's tool libraries are kept: `tool-libraries` in the settings folder (the
/// tests: their own folder). None in the browser.
fn library_dir() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return Some(std::env::temp_dir().join(format!("purecad-test-tool-libraries-{}", std::process::id())));
    }
    crate::plugin::user_storage::settings_dir().map(|d| d.join("tool-libraries"))
}

fn library_path(cmd: &str, name: &str) -> Result<std::path::PathBuf> {
    let name = name.trim();
    let ok = !name.is_empty()
        && name.chars().count() <= 60
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        && !name.eq_ignore_ascii_case("document");
    if !ok {
        return Err(bad(cmd, "a library's name is letters, digits, spaces, - and _ (at most 60), and not \"document\""));
    }
    let dir = library_dir().ok_or_else(|| bad(cmd, "tool libraries on this computer aren't available here"))?;
    Ok(dir.join(format!("{name}.json")))
}

fn read_library(cmd: &str, name: &str) -> Result<Vec<CamTool>> {
    let path = library_path(cmd, name)?;
    let meta = std::fs::metadata(&path).map_err(|_| bad(cmd, format!("no tool library {name}")))?;
    if meta.len() > 16 * 1024 * 1024 {
        return Err(bad(cmd, format!("tool library {name} is too large")));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| bad(cmd, format!("{name}: {e}")))?;
    let file: LibraryFile = serde_json::from_str(&text).map_err(|e| bad(cmd, format!("{name}: not a tool library: {e}")))?;
    Ok(file.tools)
}

fn write_library(cmd: &str, name: &str, mut tools: Vec<CamTool>) -> Result<()> {
    if tools.len() > MAX_TOOLS {
        return Err(bad(cmd, "the tool library is full"));
    }
    tools.sort_by_key(|t| t.number);
    let path = library_path(cmd, name)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| bad(cmd, format!("{}: {e}", dir.display())))?;
    }
    let text = serde_json::to_string_pretty(&LibraryFile { tools }).map_err(|e| bad(cmd, e.to_string()))?;
    // Written beside it and moved over it, so a failed write never leaves half a library.
    let part = path.with_extension("json.part");
    std::fs::write(&part, text).map_err(|e| bad(cmd, format!("{}: {e}", part.display())))?;
    std::fs::rename(&part, &path).map_err(|e| bad(cmd, format!("{}: {e}", path.display())))
}

/// `tools` with `tool` put in: replacing `replace` (or a tool with its number when new).
fn put_into(cmd: &str, tools: &mut Vec<CamTool>, tool: CamTool, replace: Option<u32>) -> Result<()> {
    match replace {
        Some(old) => {
            if !tools.iter().any(|t| t.number == old) {
                return Err(bad(cmd, format!("no tool {old} to replace")));
            }
            if tool.number != old && tools.iter().any(|t| t.number == tool.number) {
                return Err(bad(cmd, format!("there is already a tool {}", tool.number)));
            }
            tools.retain(|t| t.number != old);
        }
        None if tools.iter().any(|t| t.number == tool.number) => return Err(bad(cmd, format!("there is already a tool {}", tool.number))),
        None if tools.len() >= MAX_TOOLS => return Err(bad(cmd, "the tool library is full")),
        None => {}
    }
    tools.push(tool);
    tools.sort_by_key(|t| t.number);
    Ok(())
}

fn whole_tool(cmd: &str, v: &Value) -> Result<CamTool> {
    let tool: CamTool = serde_json::from_value(v.clone()).map_err(|e| bad(cmd, format!("`tool`: {e}")))?;
    check_tool(cmd, &tool)?;
    Ok(tool)
}

fn tool_put(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.tool.put";
    let r: ToolPut = crate::schema::read(CMD, p)?;
    if r.library.is_some() {
        return Err(bad(CMD, "`library` is for cam.library.put: this saves to the design's library"));
    }
    let tool = whole_tool(CMD, &r.tool)?;
    let number = tool.number;
    let mut tools = s.doc.cam.tools.clone();
    put_into(CMD, &mut tools, tool, r.replace)?;
    s.doc_mut().cam.tools = tools;
    Ok(json!({ "number": number }))
}

fn tool_from_library(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.tool.from_library";
    let r: LibraryCopy = crate::schema::read(CMD, p)?;
    let tools = read_library(CMD, &r.library)?;
    let picked: Vec<CamTool> = match &r.numbers {
        Some(n) => tools.into_iter().filter(|t| n.contains(&t.number)).collect(),
        None => tools,
    };
    if picked.is_empty() {
        return Err(bad(CMD, "none of those tools is in the library"));
    }
    let mut copied = Vec::new();
    for tool in picked {
        copied.push(tool.number);
        s.doc_mut().cam.put_tool(tool);
    }
    if s.doc.cam.tools.len() > MAX_TOOLS {
        return Err(bad(CMD, "the design's tool library would be too large"));
    }
    Ok(json!({ "copied": copied }))
}

fn library_list(_s: &mut Session, _p: &Value) -> Result<Value> {
    let Some(dir) = library_dir() else {
        return Ok(json!({ "libraries": [], "folder": null }));
    };
    let mut libraries = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten().take(MAX_LIBRARIES * 4) {
            let path = entry.path();
            let (Some(stem), Some("json")) = (path.file_stem().and_then(|s| s.to_str()), path.extension().and_then(|e| e.to_str())) else { continue };
            if library_path("cam.library.list", stem).is_err() {
                continue;
            }
            let count = read_library("cam.library.list", stem).map_or(0, |t| t.len());
            libraries.push(json!({ "name": stem, "tools": count }));
        }
    }
    libraries.sort_by_key(|l| l["name"].as_str().unwrap_or_default().to_lowercase());
    libraries.truncate(MAX_LIBRARIES);
    Ok(json!({ "libraries": libraries, "folder": dir.display().to_string() }))
}

fn library_tools(_s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.library.tools";
    let r: LibraryRef = crate::schema::read(CMD, p)?;
    Ok(json!({ "tools": read_library(CMD, &r.library)? }))
}

fn library_new(_s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.library.new";
    let r: LibraryRef = crate::schema::read(CMD, p)?;
    let path = library_path(CMD, &r.library)?;
    if path.exists() {
        return Err(bad(CMD, format!("there is already a tool library {}", r.library.trim())));
    }
    if let Some(dir) = path.parent()
        && std::fs::read_dir(dir).is_ok_and(|e| e.count() >= MAX_LIBRARIES)
    {
        return Err(bad(CMD, "there are too many tool libraries"));
    }
    write_library(CMD, &r.library, Vec::new())?;
    Ok(json!({ "library": r.library.trim() }))
}

fn library_put(_s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.library.put";
    let r: ToolPut = crate::schema::read(CMD, p)?;
    let library = r.library.ok_or_else(|| bad(CMD, "`library` is required"))?;
    let tool = whole_tool(CMD, &r.tool)?;
    let number = tool.number;
    let mut tools = read_library(CMD, &library)?;
    put_into(CMD, &mut tools, tool, r.replace)?;
    write_library(CMD, &library, tools)?;
    Ok(json!({ "number": number }))
}

fn library_delete_tool(_s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.library.delete_tool";
    let r: LibraryTool = crate::schema::read(CMD, p)?;
    let mut tools = read_library(CMD, &r.library)?;
    let before = tools.len();
    tools.retain(|t| t.number != r.number);
    if tools.len() == before {
        return Err(bad(CMD, format!("no tool {} in {}", r.number, r.library)));
    }
    write_library(CMD, &r.library, tools)?;
    Ok(json!({ "deleted": r.number }))
}

fn library_from_document(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.library.from_document";
    let r: LibraryCopy = crate::schema::read(CMD, p)?;
    let picked: Vec<CamTool> = s.doc.cam.tools.iter().filter(|t| r.numbers.as_ref().is_none_or(|n| n.contains(&t.number))).cloned().collect();
    if picked.is_empty() {
        return Err(bad(CMD, "the design's library has none of those tools"));
    }
    let mut tools = read_library(CMD, &r.library)?;
    let mut copied = Vec::new();
    for tool in picked {
        copied.push(tool.number);
        tools.retain(|t| t.number != tool.number);
        tools.push(tool);
    }
    write_library(CMD, &r.library, tools)?;
    Ok(json!({ "copied": copied }))
}

fn origins() -> String {
    StockPoint::ALL.iter().map(|p| p.id()).collect::<Vec<_>>().join(", ")
}

fn dialect_ids() -> Vec<String> {
    cam::dialects().iter().map(|d| d.id().to_string()).collect()
}

fn length(cmd: &str, what: &str, v: f64, min: f64, max: f64) -> Result<f64> {
    if v.is_finite() && v >= min && v <= max { Ok(v) } else { Err(bad(cmd, format!("`{what}` must be {min} to {max} mm"))) }
}

/// The setup `id`, or the design's last one.
fn setup_id(s: &Session, cmd: &str, id: Option<u64>) -> Result<u64> {
    match id {
        Some(id) if s.doc.cam.setup(id).is_some() => Ok(id),
        Some(id) => Err(bad(cmd, format!("no setup {id}"))),
        None => s.doc.cam.setups.last().map(|x| x.id).ok_or_else(|| bad(cmd, "the design has no setup: make one with New Setup first")),
    }
}

// --- operations -------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Face,
    Contour,
    Pocket,
    Adaptive,
    Drill,
    Slot,
    Trace,
    Thread,
    Bore,
    Circular,
    Engrave,
    Chamfer,
    Surface(Surface3dMethod),
}

impl Kind {
    /// The kinds a preview names, by their ids.
    const ALL: &[(&'static str, Kind)] = &[
        ("face", Kind::Face),
        ("contour", Kind::Contour),
        ("pocket", Kind::Pocket),
        ("adaptive", Kind::Adaptive),
        ("drill", Kind::Drill),
        ("slot", Kind::Slot),
        ("trace", Kind::Trace),
        ("thread", Kind::Thread),
        ("bore", Kind::Bore),
        ("circular", Kind::Circular),
        ("engrave", Kind::Engrave),
        ("chamfer", Kind::Chamfer),
        ("3d_pocket", Kind::Surface(Surface3dMethod::Pocket)),
        ("3d_adaptive", Kind::Surface(Surface3dMethod::Adaptive)),
        ("parallel", Kind::Surface(Surface3dMethod::Parallel)),
        ("3d_contour", Kind::Surface(Surface3dMethod::Contour)),
        ("steep_shallow", Kind::Surface(Surface3dMethod::SteepShallow)),
        ("horizontal", Kind::Surface(Surface3dMethod::Horizontal)),
        ("radial", Kind::Surface(Surface3dMethod::Radial)),
        ("spiral", Kind::Surface(Surface3dMethod::Spiral)),
        ("scallop", Kind::Surface(Surface3dMethod::Scallop)),
        ("pencil", Kind::Surface(Surface3dMethod::Pencil)),
    ];

    /// Whether it works at a sketch's circles rather than its profiles.
    fn at_circles(self) -> bool {
        matches!(self, Kind::Drill | Kind::Thread | Kind::Bore | Kind::Circular)
    }
}

fn face_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.face", Kind::Face)
}
fn contour_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.contour", Kind::Contour)
}
fn pocket_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.pocket", Kind::Pocket)
}
fn adaptive_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.adaptive", Kind::Adaptive)
}
/// The point halfway along an edge's points: inside the edge, never on a corner it shares (a
/// pick at a corner could be read as the upright edge there).
fn halfway(pts: &[solidcraft_kernel::api::Vec3]) -> Option<[f64; 3]> {
    let seg = |a: &solidcraft_kernel::api::Vec3, b: &solidcraft_kernel::api::Vec3| {
        let d = [b.x - a.x, b.y - a.y, b.z - a.z];
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    let total: f64 = pts.windows(2).map(|w| seg(&w[0], &w[1])).sum();
    let mut left = total / 2.0;
    for w in pts.windows(2) {
        let l = seg(&w[0], &w[1]);
        if l > 0.0 && left <= l {
            let t = left / l;
            return Some([w[0].x + (w[1].x - w[0].x) * t, w[0].y + (w[1].y - w[0].y) * t, w[0].z + (w[1].z - w[0].z) * t]);
        }
        left -= l;
    }
    pts.first().map(|p| [p.x, p.y, p.z])
}

/// As Fusion's Chain in Closed mode: one picked edge picks its whole loop.
fn chain_loop(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.chain.loop";
    let r: ChainLoopParams = crate::schema::read(CMD, p)?;
    let z = match r.setup {
        Some(id) => {
            let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
            frame(s, CMD, &setup)?.axes[2]
        }
        None => [0.0, 0.0, 1.0],
    };
    let st = s.world_state()?;
    let body = st.bodies.iter().find(|b| b.name == r.body).ok_or_else(|| bad(CMD, format!("no body {}", r.body)))?;
    let edge = usize::try_from(r.edge).map_err(|_| bad(CMD, "no such edge"))?;
    let all = body.body.edge_faces_and_points();
    if edge >= all.len() {
        return Err(bad(CMD, format!("{} has no edge {edge}", r.body)));
    }
    let edges: Vec<Value> = solidcraft_doc::cam_outline::closed_chain(body, edge, z)
        .into_iter()
        .filter_map(|i| {
            let m = halfway(&all.get(i)?.1)?;
            Some(json!({ "index": i, "mid": m }))
        })
        .collect();
    Ok(json!({ "edges": edges }))
}

/// The post processors, for the Post Library.
fn posts_list(_s: &mut Session, p: &Value) -> Result<Value> {
    let _: SetupRef = crate::schema::read("cam.posts", p)?;
    let posts: Vec<Value> = cam::dialects()
        .iter()
        .map(|d| {
            json!({ "id": d.id(), "label": d.label(), "extension": d.extension(), "arcs": d.supports_arcs(), "tool_length_offset": d.tool_length_offset() })
        })
        .collect();
    Ok(json!({ "posts": posts }))
}

/// Fusion's Hole Recognition: the setup's model's holes, a Drill for each size, its tool that
/// size, in order from the smallest.
fn hole_recognition(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.drill.recognize";
    let r: HolesParams = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let found = holes_found(s, &json!({ "setup": id })).map_err(|e| bad(CMD, e.to_string()))?;
    let groups = found["groups"].as_array().cloned().unwrap_or_default();
    if groups.is_empty() {
        return Err(bad(CMD, "no holes were found in the setup's model"));
    }
    let mut made = Vec::with_capacity(groups.len());
    for g in groups {
        let d = g["diameter"].as_f64().unwrap_or_default();
        let v = operation_new(s, &json!({ "setup": id, "hole_diameter": d, "tool_diameter": d }), "cam.drill", Kind::Drill)?;
        made.push(json!({ "operation": v["operation"], "diameter": d, "count": g["count"] }));
    }
    Ok(json!({ "setup": id, "operations": made }))
}

fn drill_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.drill", Kind::Drill)
}
fn slot_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.slot", Kind::Slot)
}
fn trace_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.trace", Kind::Trace)
}
fn thread_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.thread", Kind::Thread)
}
fn bore_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.bore", Kind::Bore)
}
fn circular_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.circular", Kind::Circular)
}
fn engrave_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.engrave", Kind::Engrave)
}
fn chamfer_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.2d.chamfer", Kind::Chamfer)
}
fn pocket3d_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.pocket", Kind::Surface(Surface3dMethod::Pocket))
}
fn adaptive3d_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.adaptive", Kind::Surface(Surface3dMethod::Adaptive))
}
fn parallel_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.parallel", Kind::Surface(Surface3dMethod::Parallel))
}
fn contour3d_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.contour", Kind::Surface(Surface3dMethod::Contour))
}
fn steep_shallow_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.steep_shallow", Kind::Surface(Surface3dMethod::SteepShallow))
}
fn horizontal_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.horizontal", Kind::Surface(Surface3dMethod::Horizontal))
}
fn radial_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.radial", Kind::Surface(Surface3dMethod::Radial))
}
fn spiral_new(s: &mut Session, p: &Value) -> Result<Value> {
    operation_new(s, p, "cam.3d.spiral", Kind::Surface(Surface3dMethod::Spiral))
}

pub(super) fn operation_new(s: &mut Session, p: &Value, cmd: &str, kind: Kind) -> Result<Value> {
    let r: OperationParams = crate::schema::read(cmd, p)?;
    if r.kind.is_some() {
        return Err(bad(cmd, "`kind` is for cam.operation.heights and cam.operation.chains"));
    }
    let (setup_id, op) = new_operation(s, cmd, kind, &r, false)?;
    let id = op.id;
    if let Some(slot) = s.doc_mut().cam.setup_mut(setup_id) {
        slot.operations.push(op);
    }
    Ok(json!({ "operation": id, "setup": setup_id }))
}

/// The operation `r` makes, with the setup it goes in; `preview`: not kept, so it takes no id.
fn new_operation(s: &mut Session, cmd: &str, kind: Kind, r: &OperationParams, preview: bool) -> Result<(u64, CamOperation)> {
    if r.operation.is_some() {
        return Err(bad(cmd, "`operation` is for cam.operation.edit"));
    }
    let setup_id = setup_id(s, cmd, r.setup)?;
    let setup = s.doc.cam.setup(setup_id).cloned().ok_or_else(|| bad(cmd, format!("no setup {setup_id}")))?;
    if setup.operations.len() >= MAX_OPERATIONS {
        return Err(bad(cmd, "too many operations in the setup"));
    }
    let diameter = r.tool_diameter.unwrap_or(if kind == Kind::Drill { 5.0 } else { 6.0 });
    let diameter = length(cmd, "tool_diameter", diameter, 0.05, 200.0)?;
    let number = match r.tool_number {
        Some(n) => n,
        // A tool of the same diameter and shape keeps its number; another shape gets its own
        // (a 3D finishing's ball beside a roughing's flat end mill of the same diameter).
        None => {
            let shape = match kind {
                Kind::Drill => CamToolShape::Drill,
                Kind::Engrave | Kind::Chamfer => CamToolShape::VBit,
                Kind::Surface(m) if !m.roughs() => CamToolShape::BallEndMill,
                _ => CamToolShape::FlatEndMill,
            };
            let shape = r.tool_shape.as_deref().and_then(CamToolShape::from_id).unwrap_or(shape);
            tool_number_for(&setup, diameter, shape)
        }
    };
    let tool = match kind {
        Kind::Drill => CamTool::drill(number, diameter),
        // Engraving and chamfers: a 90 degree V-bit with a sharp point.
        Kind::Engrave | Kind::Chamfer => {
            let mut t = CamTool::end_mill(number, diameter);
            t.shape = CamToolShape::VBit;
            t.extra.tip_angle = Some(90.0);
            t
        }
        // 3D finishing: a ball end mill.
        Kind::Surface(m) if !m.roughs() => {
            let mut t = CamTool::end_mill(number, diameter);
            t.shape = CamToolShape::BallEndMill;
            t
        }
        _ => CamTool::end_mill(number, diameter),
    };
    // A preview places heights before anything is picked: no sketch is then none.
    let sketch = || match (r.sketch, preview) {
        (Some(id), _) => Ok(id),
        (None, true) => Ok(0),
        (None, false) if kind.at_circles() => Err(bad(cmd, "`sketch` is required: the sketch whose circles it works at")),
        (None, false) => Err(bad(cmd, "`sketch` is required: the sketch whose profiles it cuts")),
    };
    let has_chains = r.chains.as_ref().is_some_and(|c| !c.is_empty());
    let geometry = |s: &Session| -> Result<CamProfiles> {
        let sketch = if has_chains { r.sketch.unwrap_or(0) } else { sketch()? };
        let axis = super::cam_multiaxis::creation_axis(s, cmd, &setup, r, tool_axis(&setup))?;
        let mut g = profiles_of(s, cmd, sketch, r.profiles.as_deref(), axis)?;
        if let Some(chains) = &r.chains {
            g.chains = chains_of(s, cmd, chains)?;
        }
        Ok(g)
    };
    let depth = |default: f64| -> Result<f64> { length(cmd, "depth", r.depth.unwrap_or(default), 0.0, 1000.0) };
    let op_kind = match kind {
        Kind::Face => CamOperationKind::Face {
            depth: r.depth.map(|d| length(cmd, "depth", d, 0.0, 1000.0)).transpose()?,
            stepover: None,
            // Fusion's Stock Contours: only when something is picked.
            stock_contours: if r.sketch.is_some() || has_chains { Some(geometry(s)?) } else { None },
        },
        Kind::Contour => CamOperationKind::Contour { geometry: geometry(s)?, side: ContourSide::Outside, depth: depth(3.0)?, tabs: None },
        Kind::Pocket => CamOperationKind::Pocket { geometry: geometry(s)?, depth: depth(3.0)?, stepover: None },
        Kind::Adaptive => CamOperationKind::Adaptive { geometry: geometry(s)?, depth: depth(3.0)?, stepover: None },
        Kind::Drill => match r.hole_diameter {
            // Hole selection: as deep as the deepest such hole goes below the stock's top, and
            // past a through hole's bottom by the drill's point.
            Some(d) => {
                let d = length(cmd, "hole_diameter", d, 0.01, 1000.0)?;
                let frame = frame(s, cmd, &setup)?;
                let found = picked_holes(s, cmd, &setup, &frame, d)?;
                let deepest = found.iter().map(|h| frame.stock_top() - h.bottom).fold(0.0, f64::max);
                let through = found.iter().any(|h| (h.bottom - frame.model.0[2]).abs() < 1e-3);
                let auto = deepest + if through { 0.3 * diameter } else { 0.0 };
                CamOperationKind::Drill { sketch: 0, depth: depth(auto)?, peck: false, cycle: CamHoleCycle::Drill, hole_diameter: Some(d) }
            }
            None => CamOperationKind::Drill { sketch: sketch()?, depth: depth(5.0)?, peck: false, cycle: CamHoleCycle::Drill, hole_diameter: None },
        },
        Kind::Slot => CamOperationKind::Slot { geometry: geometry(s)?, depth: depth(3.0)? },
        Kind::Trace => CamOperationKind::Trace { geometry: geometry(s)?, depth: depth(1.0)?, side: TraceSide::Center },
        Kind::Engrave => CamOperationKind::Trace { geometry: geometry(s)?, depth: depth(0.5)?, side: TraceSide::Center },
        Kind::Thread => CamOperationKind::Thread { sketch: sketch()?, depth: depth(10.0)?, pitch: 1.0, external: false, left_hand: false },
        Kind::Bore => CamOperationKind::Bore { sketch: sketch()?, depth: depth(5.0)?, pitch: None },
        Kind::Circular => CamOperationKind::Circular { sketch: sketch()?, depth: depth(5.0)?, boss: false, stepover: None },
        Kind::Chamfer => CamOperationKind::Chamfer { geometry: geometry(s)?, side: ContourSide::Outside, width: 0.5, tip_offset: 0.1 },
        Kind::Surface(method) => CamOperationKind::Surface3d {
            method,
            stepover: None,
            angle: 0.0,
            slope: None,
            center: None,
            depth: r.depth.map(|d| length(cmd, "depth", d, 0.0, 1000.0)).transpose()?,
            options: Default::default(),
        },
    };
    let id = if preview { 0 } else { s.doc_mut().allocate_id()? };
    // Counted by name too: an engraving is a trace underneath, and the 3D methods one kind, but
    // each is numbered apart.
    let base = if kind == Kind::Engrave { "Engrave" } else { default_name(&op_kind) };
    let count =
        setup.operations.iter().filter(|o| std::mem::discriminant(&o.kind) == std::mem::discriminant(&op_kind) && o.name.starts_with(base)).count()
            + 1;
    let name = format!("{base}{count}");
    let mut op = CamOperation {
        id,
        name,
        tool,
        step_down: None,
        stock_to_leave: 0.0,
        suppressed: false,
        heights: Default::default(),
        linking: Default::default(),
        passes: Default::default(),
        positions: Default::default(),
        tool_orientation: None,
        kind: op_kind,
    };
    apply_operation(s, cmd, &mut op, r)?;
    Ok((setup_id, op))
}

fn default_name(kind: &CamOperationKind) -> &'static str {
    match kind {
        CamOperationKind::Face { .. } => "Face",
        CamOperationKind::Contour { .. } => "2D Contour",
        CamOperationKind::Pocket { .. } => "2D Pocket",
        CamOperationKind::Adaptive { .. } => "2D Adaptive",
        CamOperationKind::Drill { .. } => "Drill",
        CamOperationKind::Bore { .. } => "Bore",
        CamOperationKind::Circular { .. } => "Circular",
        CamOperationKind::Thread { .. } => "Thread",
        CamOperationKind::Slot { .. } => "Slot",
        CamOperationKind::Trace { .. } => "Trace",
        CamOperationKind::Chamfer { .. } => "2D Chamfer",
        CamOperationKind::Surface3d { method, .. } => method.label(),
        CamOperationKind::ProfileCut { .. } => "2D Profile",
    }
}

/// A tool of the same diameter and kind already in the setup keeps its number; a new one takes the
/// next free number.
fn tool_number_for(setup: &CamSetup, diameter: f64, shape: CamToolShape) -> u32 {
    let same = setup.operations.iter().find(|o| (o.tool.diameter - diameter).abs() < 1e-9 && o.tool.shape == shape);
    match same {
        Some(o) => o.tool.number,
        None => setup.operations.iter().map(|o| o.tool.number).max().unwrap_or(0) + 1,
    }
}

fn operation_edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.operation.edit";
    let r: OperationParams = crate::schema::read(CMD, p)?;
    if r.kind.is_some() {
        return Err(bad(CMD, "`kind` is for cam.operation.heights and cam.operation.chains"));
    }
    let (setup_id, op) = edited_operation(s, CMD, &r)?;
    let id = op.id;
    if let Some(slot) = s.doc_mut().cam.setup_mut(setup_id).and_then(|x| x.operations.iter_mut().find(|o| o.id == id)) {
        *slot = op;
    }
    Ok(json!({ "operation": id, "setup": setup_id }))
}

/// The operation `r` edits, as the edit leaves it, with its setup (not kept).
fn edited_operation(s: &Session, cmd: &str, r: &OperationParams) -> Result<(u64, CamOperation)> {
    let id = r.operation.ok_or_else(|| bad(cmd, "`operation` is required"))?;
    let (setup_id, mut op) = find_operation(s, id).ok_or_else(|| bad(cmd, format!("no operation {id}")))?;
    let axis = s.doc.cam.setup(setup_id).map_or([0.0, 0.0, 1.0], tool_axis);
    if let Some(diameter) = r.tool_diameter {
        op.tool.diameter = length(cmd, "tool_diameter", diameter, 0.05, 200.0)?;
    }
    if let Some(sketch) = r.sketch {
        if let Some(geometry) = op.kind.geometry_mut() {
            let chains = std::mem::take(&mut geometry.chains);
            *geometry = profiles_of(s, cmd, sketch, r.profiles.as_deref(), axis)?;
            geometry.chains = chains;
        } else if let Some(slot) = op.kind.circles_sketch_mut() {
            *slot = sketch;
            // A sketch's circles in place of hole selection.
            if let CamOperationKind::Drill { hole_diameter, .. } = &mut op.kind {
                *hole_diameter = None;
            }
        } else {
            return Err(bad(cmd, "a face operation cuts no sketch"));
        }
    } else if let Some(indices) = r.profiles.as_deref()
        && let Some(geometry) = op.kind.geometry_mut()
    {
        let chains = std::mem::take(&mut geometry.chains);
        *geometry = profiles_of(s, cmd, geometry.sketch, Some(indices), axis)?;
        geometry.chains = chains;
    }
    if let Some(chains) = &r.chains {
        let chains = chains_of(s, cmd, chains)?;
        match op.kind.geometry_mut() {
            Some(geometry) => geometry.chains = chains,
            None => return Err(bad(cmd, "only an operation that cuts outlines cuts chains")),
        }
    }
    if let Some(depth) = r.depth {
        let depth = length(cmd, "depth", depth, 0.0, 1000.0)?;
        match &mut op.kind {
            CamOperationKind::Face { depth: slot, .. } => *slot = Some(depth),
            CamOperationKind::Chamfer { .. } => return Err(bad(cmd, "a chamfer's depth comes from its width and tool: give `width`")),
            kind => {
                if let Some(slot) = kind.depth_mut() {
                    *slot = depth;
                }
            }
        }
    }
    apply_operation(s, cmd, &mut op, r)?;
    Ok((setup_id, op))
}

/// Where an operation's heights lie, as `r` would make or leave it, without keeping it: each
/// height's work Z and its plane over the stock (four world corners), for the view to draw
/// while the Heights tab is open.
/// The operation a preview shows, not saved: the one `operation` names with the parameters
/// changed, or a new one of `kind`.
/// The setup, the frame and the operation a read-only preview of an operation works on: the
/// frame is the operation's own when it has a tool orientation (`cam_multiaxis`).
pub(super) fn previewed(s: &mut Session, cmd: &str, p: &Value) -> Result<(CamSetup, Frame, CamOperation)> {
    let r: OperationParams = crate::schema::read(cmd, p)?;
    let (setup_id, op) = match (r.operation, r.kind.as_deref()) {
        (Some(_), _) => edited_operation(s, cmd, &r)?,
        (None, Some(kind)) => {
            let Some(&(_, kind)) = Kind::ALL.iter().find(|(id, _)| *id == kind) else {
                let ids: Vec<&str> = Kind::ALL.iter().map(|(id, _)| *id).collect();
                return Err(bad(cmd, format!("`kind` must be one of {}, not `{kind}`", ids.join(", "))));
            };
            new_operation(s, cmd, kind, &r, true)?
        }
        (None, None) => return Err(bad(cmd, "give `operation` (an edit) or `kind` (a new operation)")),
    };
    let setup = s.doc.cam.setup(setup_id).cloned().ok_or_else(|| bad(cmd, format!("no setup {setup_id}")))?;
    let frame = frame(s, cmd, &setup)?;
    let frame = match super::cam_orientation::op_frame(s, cmd, &setup, &frame, &op)? {
        Some((_, own)) => own,
        None => frame,
    };
    Ok((setup, frame, op))
}

fn operation_heights(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.operation.heights";
    let (setup, frame, op) = previewed(s, CMD, p)?;
    let (h, top, bottom, feed) = resolve_heights(s, CMD, &setup, &frame, &op)?;
    let (lo, hi) = frame.stock;
    // A hair past the stock, as Fusion draws its planes.
    let grow = ((hi[0] - lo[0]).max(hi[1] - lo[1]) * 0.08).max(1.0);
    let plane = |z: f64| -> Vec<[f64; 3]> {
        [[lo[0] - grow, lo[1] - grow], [hi[0] + grow, lo[1] - grow], [hi[0] + grow, hi[1] + grow], [lo[0] - grow, hi[1] + grow]]
            .into_iter()
            .map(|[x, y]| frame.to_world([x, y, z]))
            .collect()
    };
    let level = |name: &str, z: f64| json!({ "name": name, "z": z, "corners": plane(z) });
    Ok(json!({
        "heights": [
            level("clearance", h.clearance),
            level("retract", h.retract),
            level("feed", feed),
            level("top", top),
            level("bottom", bottom),
        ]
    }))
}

/// The chains an operation cuts, as the view draws them while one is edited: each loop's
/// points in world space at the operation's bottom, and an arrow on its first segment the way
/// the tool runs it (climbing: clockwise round an outside, counter-clockwise inside; an open
/// chain along its path). A chain that cannot be read comes out with no loops.
fn operation_chains(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.operation.chains";
    use super::cam_chains::Cut;
    let (setup, frame, op) = previewed(s, CMD, p)?;
    let (chains, side) = match &op.kind {
        CamOperationKind::Contour { geometry, side, .. } => (&geometry.chains, *side),
        CamOperationKind::Pocket { geometry, .. } | CamOperationKind::Adaptive { geometry, .. } | CamOperationKind::Slot { geometry, .. } => {
            (&geometry.chains, ContourSide::Inside)
        }
        CamOperationKind::Trace { geometry, .. } => (&geometry.chains, ContourSide::On),
        CamOperationKind::Chamfer { geometry, side, .. } => (&geometry.chains, *side),
        _ => return Ok(json!({ "chains": [] })),
    };
    let z = match resolve_heights(s, CMD, &setup, &frame, &op) {
        Ok((_, _, bottom, _)) => bottom,
        Err(_) => frame.stock.1[2],
    };
    let tolerance = op.passes.tolerance.unwrap_or(0.01);
    let climb = op.linking.direction == CutDirection::Climb;
    let world = |p: [f64; 2]| frame.to_world([p[0], p[1], z]);
    let mut out = Vec::new();
    for (index, chain) in chains.iter().enumerate() {
        let loops = super::cam_chains::chain_loops(s, CMD, &frame, chain, tolerance, super::cam_chains::OpenCut { offset: 0.0 }).unwrap_or_default();
        let mut shown = Vec::new();
        for l in loops {
            let outside = match l.cut {
                Cut::Open => None,
                Cut::Outside => Some(true),
                Cut::Inside => Some(false),
                Cut::Operation(flip) => match side {
                    ContourSide::On => None,
                    ContourSide::Outside => Some(!flip),
                    ContourSide::Inside => Some(flip),
                },
            };
            // Climbing leaves the material on the tool's right.
            let contour = match outside {
                Some(outside) if l.contour.closed => l.contour.oriented(!(outside == climb)),
                _ => l.contour,
            };
            let segments = contour.segments();
            let Some(first) = segments.first() else { continue };
            let mut points: Vec<[f64; 3]> = Vec::new();
            for seg in &segments {
                points.extend(sampled(seg).into_iter().map(world));
            }
            if let Some(last) = segments.last() {
                points.push(world(last.end));
            }
            let (at, dir) = midway(first);
            let tip = frame.to_world([at[0] + dir[0], at[1] + dir[1], z]);
            // The tool's side, where Fusion draws the arrow: left of the way it runs when
            // climbing (the part on its right), right when conventional.
            let len = cam::plane::length(dir[0], dir[1]).max(1e-12);
            let k = if climb { 1.0 } else { -1.0 };
            let side = frame.to_world([at[0] - k * dir[1] / len, at[1] + k * dir[0] / len, z]);
            let at = world(at);
            shown.push(json!({
                "points": points,
                "closed": contour.closed,
                "arrow": {
                    "at": at,
                    "dir": [tip[0] - at[0], tip[1] - at[1], tip[2] - at[2]],
                    "out": [side[0] - at[0], side[1] - at[1], side[2] - at[2]],
                },
            }));
        }
        out.push(json!({ "index": index, "loops": shown }));
    }
    Ok(json!({ "chains": out }))
}

/// A segment's start and points along it (an arc's every few degrees), not its end.
fn sampled(seg: &cam::geom::Segment) -> Vec<[f64; 2]> {
    let Some((c, ccw)) = seg.arc else { return vec![seg.start] };
    let a0 = cam::plane::angle(seg.start[1] - c[1], seg.start[0] - c[0]);
    let a1 = cam::plane::angle(seg.end[1] - c[1], seg.end[0] - c[0]);
    let mut sweep = a1 - a0;
    if ccw && sweep <= 1e-12 {
        sweep += std::f64::consts::TAU;
    } else if !ccw && sweep >= -1e-12 {
        sweep -= std::f64::consts::TAU;
    }
    let r = cam::plane::length(seg.start[0] - c[0], seg.start[1] - c[1]);
    let steps = ((sweep.abs() / 0.1).ceil() as usize).clamp(2, 128);
    (0..steps)
        .map(|k| {
            let a = a0 + sweep * k as f64 / steps as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// The middle of a segment and the unit way along it there.
fn midway(seg: &cam::geom::Segment) -> ([f64; 2], [f64; 2]) {
    let unit = |v: [f64; 2]| {
        let n = cam::plane::length(v[0], v[1]);
        if n > 1e-12 { [v[0] / n, v[1] / n] } else { [1.0, 0.0] }
    };
    match seg.arc {
        None => {
            ([(seg.start[0] + seg.end[0]) / 2.0, (seg.start[1] + seg.end[1]) / 2.0], unit([seg.end[0] - seg.start[0], seg.end[1] - seg.start[1]]))
        }
        Some((c, ccw)) => {
            let points = sampled(seg);
            let at = points.get(points.len() / 2).copied().unwrap_or(seg.start);
            let radial = [at[0] - c[0], at[1] - c[1]];
            let tangent = if ccw { [-radial[1], radial[0]] } else { [radial[1], -radial[0]] };
            (at, unit(tangent))
        }
    }
}

fn operation_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.operation.delete";
    let r: OperationRef = crate::schema::read(CMD, p)?;
    let (setup_id, _) = find_operation(s, r.operation).ok_or_else(|| bad(CMD, format!("no operation {}", r.operation)))?;
    if let Some(setup) = s.doc_mut().cam.setup_mut(setup_id) {
        setup.operations.retain(|o| o.id != r.operation);
    }
    Ok(json!({ "deleted": r.operation }))
}

/// A name for a copy, as Fusion names one: "Name (2)", the next free number.
fn copy_name(name: &str, taken: &[String]) -> String {
    let base = match name.rsplit_once(" (") {
        Some((b, n)) if n.strip_suffix(')').is_some_and(|n| n.parse::<u32>().is_ok()) => b,
        _ => name,
    };
    (2..).map(|n| format!("{base} ({n})")).find(|c| !taken.contains(c)).unwrap_or_else(|| format!("{base} (2)"))
}

fn operation_duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.operation.duplicate";
    let r: OperationRef = crate::schema::read(CMD, p)?;
    let (setup_id, op) = find_operation(s, r.operation).ok_or_else(|| bad(CMD, format!("no operation {}", r.operation)))?;
    let taken: Vec<String> = s.doc.cam.setup(setup_id).map(|x| x.operations.iter().map(|o| o.name.clone()).collect()).unwrap_or_default();
    let mut copy = op;
    copy.id = s.doc_mut().allocate_id()?;
    copy.name = copy_name(&copy.name, &taken);
    let id = copy.id;
    if let Some(setup) = s.doc_mut().cam.setup_mut(setup_id) {
        let at = setup.operations.iter().position(|o| o.id == r.operation).map_or(setup.operations.len(), |i| i + 1);
        setup.operations.insert(at, copy);
    }
    Ok(json!({ "operation": id, "setup": setup_id }))
}

fn setup_duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup.duplicate";
    let r: SetupRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let mut copy = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let taken: Vec<String> = s.doc.cam.setups.iter().map(|x| x.name.clone()).collect();
    copy.id = s.doc_mut().allocate_id()?;
    copy.name = copy_name(&copy.name, &taken);
    for op in &mut copy.operations {
        op.id = s.doc_mut().allocate_id()?;
    }
    // A turning setup's operations (PureCAD, CAM phase 3) get new ids too.
    for op in copy.turning.iter_mut().flat_map(|t| t.operations.iter_mut()) {
        op.id = s.doc_mut().allocate_id()?;
    }
    let new = copy.id;
    let at = s.doc.cam.setups.iter().position(|x| x.id == id).map_or(s.doc.cam.setups.len(), |i| i + 1);
    s.doc_mut().cam.setups.insert(at, copy);
    Ok(json!({ "setup": new }))
}

fn find_operation(s: &Session, id: u64) -> Option<(u64, CamOperation)> {
    s.doc.cam.setups.iter().find_map(|setup| setup.operations.iter().find(|o| o.id == id).map(|o| (setup.id, o.clone())))
}

/// The settings every operation shares, and each kind's own.
fn apply_operation(s: &Session, cmd: &str, op: &mut CamOperation, r: &OperationParams) -> Result<()> {
    if let Some(n) = r.library_tool {
        op.tool = s.doc.cam.tool(n).cloned().ok_or_else(|| bad(cmd, format!("no tool {n} in the tool library")))?;
        if let Some(diameter) = r.tool_diameter {
            op.tool.diameter = length(cmd, "tool_diameter", diameter, 0.05, 200.0)?;
        }
    }
    if let Some(shape) = &r.tool_shape {
        op.tool.shape = tool_shape(cmd, shape)?;
    }
    apply_linking(s, cmd, op, r)?;
    apply_passes(cmd, op, r)?;
    if let Some(t) = &r.tool_orientation {
        super::cam_orientation::apply(s, cmd, op, t)?;
    }
    if let Some(name) = &r.tool_name {
        if name.chars().count() > 120 {
            return Err(bad(cmd, "`tool_name` must be at most 120 characters"));
        }
        op.tool.name = name.trim().to_string();
    }
    for (value, slot, what) in [
        (&r.clearance_height, &mut op.heights.clearance, "clearance_height"),
        (&r.retract_height, &mut op.heights.retract, "retract_height"),
        (&r.top_height, &mut op.heights.top, "top_height"),
        (&r.feed_height, &mut op.heights.feed, "feed_height"),
        (&r.bottom_height, &mut op.heights.bottom, "bottom_height"),
    ] {
        if let Some(h) = value {
            *slot = height(cmd, what, h)?;
        }
    }
    // A height may be measured from another (a loop between them is refused when generated),
    // but not from itself; only the feed height can be disabled.
    let h = &op.heights;
    let own = [
        (h.clearance, HeightFrom::ClearanceHeight, "clearance"),
        (h.retract, HeightFrom::Retract, "retract"),
        (h.feed, HeightFrom::FeedHeight, "feed"),
        (h.top, HeightFrom::TopHeight, "top"),
        (h.bottom, HeightFrom::BottomHeight, "bottom"),
    ];
    for (height, itself, what) in own {
        let Some(height) = height else { continue };
        if height.from == itself {
            return Err(bad(cmd, format!("the {what} height cannot be measured from itself")));
        }
        if height.from == HeightFrom::Disabled && what != "feed" {
            return Err(bad(cmd, "only the feed height can be disabled"));
        }
    }
    if let Some(name) = &r.name {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return Err(bad(cmd, "`name` must be 1 to 120 characters"));
        }
        op.name = name.to_string();
    }
    if let Some(n) = r.tool_number {
        if n == 0 || n > 9999 {
            return Err(bad(cmd, "`tool_number` must be 1 to 9999"));
        }
        op.tool.number = n;
    }
    if let Some(n) = r.flutes {
        if n == 0 || n > 20 {
            return Err(bad(cmd, "`flutes` must be 1 to 20"));
        }
        op.tool.flutes = n;
    }
    if let Some(v) = r.flute_length {
        op.tool.flute_length = length(cmd, "flute_length", v, 0.1, 500.0)?;
    }
    if let Some(v) = r.rpm {
        op.tool.spindle_rpm = length(cmd, "rpm", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = r.feed {
        op.tool.feed = length(cmd, "feed", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = r.plunge_feed {
        op.tool.plunge_feed = length(cmd, "plunge_feed", v, 1.0, 100_000.0)?;
    }
    if let Some(v) = r.step_down {
        op.step_down = Some(length(cmd, "step_down", v, 0.01, 500.0)?);
    }
    if let Some(v) = r.stock_to_leave {
        op.stock_to_leave = length(cmd, "stock_to_leave", v, 0.0, 100.0)?;
    }
    if let Some(v) = r.suppressed {
        op.suppressed = v;
    }
    if let Some(v) = r.stepover {
        let v = Some(length(cmd, "stepover", v, 0.01, 200.0)?);
        match &mut op.kind {
            CamOperationKind::Face { stepover, .. }
            | CamOperationKind::Pocket { stepover, .. }
            | CamOperationKind::Adaptive { stepover, .. }
            | CamOperationKind::Circular { stepover, .. }
            | CamOperationKind::Surface3d { stepover, .. } => {
                *stepover = v;
            }
            _ => return Err(bad(cmd, "`stepover` is for face, pocket, adaptive, circular and 3D operations")),
        }
    }
    if let Some(side) = &r.side {
        match &mut op.kind {
            CamOperationKind::Contour { side: slot, .. } => {
                *slot = match side.as_str() {
                    "outside" => ContourSide::Outside,
                    "inside" => ContourSide::Inside,
                    "on" => ContourSide::On,
                    _ => return Err(bad(cmd, "`side` must be outside, inside or on")),
                };
            }
            CamOperationKind::Chamfer { side: slot, .. } => {
                *slot = match side.as_str() {
                    "outside" => ContourSide::Outside,
                    "inside" => ContourSide::Inside,
                    _ => return Err(bad(cmd, "a chamfer's `side` must be outside or inside")),
                };
            }
            CamOperationKind::Trace { side: slot, .. } => {
                *slot = match side.as_str() {
                    "center" | "on" => TraceSide::Center,
                    "left" => TraceSide::Left,
                    "right" => TraceSide::Right,
                    _ => return Err(bad(cmd, "a trace's `side` must be center, left or right")),
                };
            }
            _ => return Err(bad(cmd, "`side` is for contour, trace and chamfer operations")),
        }
    }
    if r.tabs.is_some() || r.tab_width.is_some() || r.tab_height.is_some() {
        let CamOperationKind::Contour { tabs, .. } = &mut op.kind else {
            return Err(bad(cmd, "tabs are for contour operations"));
        };
        let count = r.tabs.unwrap_or_else(|| tabs.map_or(4, |t| t.count));
        if count > 100 {
            return Err(bad(cmd, "`tabs` must be at most 100"));
        }
        *tabs = (count > 0)
            .then(|| -> Result<CamTabs> {
                Ok(CamTabs {
                    count,
                    width: length(cmd, "tab_width", r.tab_width.unwrap_or_else(|| tabs.map_or(6.0, |t| t.width)), 0.1, 200.0)?,
                    height: length(cmd, "tab_height", r.tab_height.unwrap_or_else(|| tabs.map_or(2.0, |t| t.height)), 0.1, 200.0)?,
                })
            })
            .transpose()?;
    }
    if let Some(peck) = r.peck {
        let CamOperationKind::Drill { peck: slot, .. } = &mut op.kind else {
            return Err(bad(cmd, "`peck` is for drilling"));
        };
        *slot = peck;
    }
    super::cam_3d::apply(s, cmd, op, r)?;
    apply_round_and_edge(cmd, op, r)
}

/// The new operations' own settings: a drill's cycle, a thread's, a bore's or a tap's pitch, a
/// circular boss, a chamfer's width and tip offset.
fn apply_round_and_edge(cmd: &str, op: &mut CamOperation, r: &OperationParams) -> Result<()> {
    if let Some(d) = r.hole_diameter {
        let CamOperationKind::Drill { hole_diameter, .. } = &mut op.kind else {
            return Err(bad(cmd, "`hole_diameter` is for drilling"));
        };
        *hole_diameter = Some(length(cmd, "hole_diameter", d, 0.01, 1000.0)?);
    }
    let seconds = |v: f64| -> Result<f64> {
        if v.is_finite() && (0.0..=300.0).contains(&v) { Ok(v) } else { Err(bad(cmd, "`dwell` must be 0 to 300 seconds")) }
    };
    if r.cycle.is_some() || r.dwell.is_some() || (r.pitch.is_some() && matches!(op.kind, CamOperationKind::Drill { .. })) {
        let CamOperationKind::Drill { cycle, .. } = &mut op.kind else {
            if r.cycle.is_some() || r.dwell.is_some() {
                return Err(bad(cmd, "`cycle` and `dwell` are for drilling"));
            }
            return Ok(());
        };
        let kind = r.cycle.clone().unwrap_or_else(|| {
            match cycle {
                CamHoleCycle::Drill => "drill",
                CamHoleCycle::ChipBreak => "chip_break",
                CamHoleCycle::Dwell { .. } => "dwell",
                CamHoleCycle::Tap { .. } => "tap",
                CamHoleCycle::Bore { .. } => "bore",
            }
            .to_string()
        });
        let old_dwell = match *cycle {
            CamHoleCycle::Dwell { seconds } => seconds,
            CamHoleCycle::Bore { dwell } => dwell,
            _ => 0.5,
        };
        let old_pitch = match *cycle {
            CamHoleCycle::Tap { pitch, .. } => pitch,
            _ => 1.0,
        };
        let old_left = matches!(*cycle, CamHoleCycle::Tap { left_hand: true, .. });
        *cycle = match kind.as_str() {
            "drill" => CamHoleCycle::Drill,
            "chip_break" => CamHoleCycle::ChipBreak,
            "dwell" => {
                let s = seconds(r.dwell.unwrap_or(old_dwell))?;
                if s <= 0.0 {
                    return Err(bad(cmd, "a dwell cycle's `dwell` must be more than zero"));
                }
                CamHoleCycle::Dwell { seconds: s }
            }
            "tap" => CamHoleCycle::Tap {
                pitch: length(cmd, "pitch", r.pitch.unwrap_or(old_pitch), 0.05, 10.0)?,
                left_hand: r.left_hand.unwrap_or(old_left),
            },
            "bore" => {
                CamHoleCycle::Bore { dwell: seconds(r.dwell.unwrap_or(if matches!(*cycle, CamHoleCycle::Bore { .. }) { old_dwell } else { 0.0 }))? }
            }
            _ => return Err(bad(cmd, "`cycle` must be drill, chip_break, dwell, tap or bore")),
        };
        return Ok(());
    }
    match &mut op.kind {
        CamOperationKind::Thread { pitch, external, left_hand, .. } => {
            if let Some(v) = r.pitch {
                *pitch = length(cmd, "pitch", v, 0.1, 10.0)?;
            }
            if let Some(v) = r.external {
                *external = v;
            }
            if let Some(v) = r.left_hand {
                *left_hand = v;
            }
        }
        CamOperationKind::Bore { pitch, .. } => {
            if let Some(v) = r.pitch {
                *pitch = Some(length(cmd, "pitch", v, 0.01, 100.0)?);
            }
        }
        CamOperationKind::Circular { boss, .. } => {
            if let Some(v) = r.boss {
                *boss = v;
            }
        }
        CamOperationKind::Chamfer { width, tip_offset, .. } => {
            if let Some(v) = r.width {
                *width = length(cmd, "width", v, 0.01, 100.0)?;
            }
            if let Some(v) = r.tip_offset {
                *tip_offset = length(cmd, "tip_offset", v, 0.0, 100.0)?;
            }
        }
        CamOperationKind::Surface3d { angle, slope, center, depth, .. } => {
            if let Some(v) = r.angle {
                if !(v.is_finite() && (-360.0..=360.0).contains(&v)) {
                    return Err(bad(cmd, "`angle` must be -360 to 360 degrees"));
                }
                *angle = v;
            }
            if let Some(v) = r.slope {
                if !(v.is_finite() && (0.0..=90.0).contains(&v)) {
                    return Err(bad(cmd, "`slope` must be 0 to 90 degrees"));
                }
                *slope = Some(v);
            }
            if let Some(c) = r.center {
                if !c.iter().all(|v| v.is_finite() && v.abs() <= 1e6) {
                    return Err(bad(cmd, "`center` must be two numbers within a kilometre"));
                }
                *center = Some(c);
            }
            if let Some(v) = r.depth {
                *depth = Some(length(cmd, "depth", v, 0.0, 1000.0)?);
            }
        }
        _ => {}
    }
    let only =
        |given: bool, what: &str, for_what: &str| -> Result<()> { if given { Err(bad(cmd, format!("`{what}` is for {for_what}"))) } else { Ok(()) } };
    let k = &op.kind;
    only(r.pitch.is_some() && !matches!(k, CamOperationKind::Thread { .. } | CamOperationKind::Bore { .. }), "pitch", "threads, bores and taps")?;
    only(r.external.is_some() && !matches!(k, CamOperationKind::Thread { .. }), "external", "threads")?;
    only(r.left_hand.is_some() && !matches!(k, CamOperationKind::Thread { .. }), "left_hand", "threads and taps")?;
    only(r.boss.is_some() && !matches!(k, CamOperationKind::Circular { .. }), "boss", "circular operations")?;
    only((r.width.is_some() || r.tip_offset.is_some()) && !matches!(k, CamOperationKind::Chamfer { .. }), "width", "chamfers")?;
    let surface = matches!(k, CamOperationKind::Surface3d { .. });
    only((r.angle.is_some() || r.slope.is_some() || r.center.is_some()) && !surface, "angle, slope and center", "3D operations")?;
    Ok(())
}

/// Direction, entry and lead-in.
fn apply_linking(s: &Session, cmd: &str, op: &mut CamOperation, r: &OperationParams) -> Result<()> {
    let l = &mut op.linking;
    if let Some(d) = &r.direction {
        l.direction = match d.as_str() {
            "climb" => CutDirection::Climb,
            "conventional" => CutDirection::Conventional,
            _ => return Err(bad(cmd, "`direction` must be climb or conventional")),
        };
    }
    let angle = |a: Option<f64>, old: f64| -> Result<f64> {
        let a = a.unwrap_or(old);
        if a.is_finite() && a > 0.0 && a < 90.0 { Ok(a) } else { Err(bad(cmd, "`ramp_angle` must be more than 0 and less than 90 degrees")) }
    };
    let (old_angle, old_radius) = match l.entry {
        CamEntry::Ramp { angle } => (angle, op.tool.diameter / 4.0),
        CamEntry::Helix { radius, angle } => (angle, radius),
        CamEntry::Plunge => (2.0, op.tool.diameter / 4.0),
    };
    let kind = r.entry.as_deref().map(str::to_string).or_else(|| {
        (r.ramp_angle.is_some() || r.helix_radius.is_some()).then(|| match l.entry {
            CamEntry::Helix { .. } => "helix".to_string(),
            _ => "ramp".to_string(),
        })
    });
    if let Some(kind) = kind {
        l.entry = match kind.as_str() {
            "plunge" => CamEntry::Plunge,
            "ramp" => CamEntry::Ramp { angle: angle(r.ramp_angle, old_angle)? },
            "helix" => CamEntry::Helix {
                radius: length(cmd, "helix_radius", r.helix_radius.unwrap_or(old_radius), 0.01, 1000.0)?,
                angle: angle(r.ramp_angle, old_angle)?,
            },
            _ => return Err(bad(cmd, "`entry` must be plunge, ramp or helix")),
        };
    }
    let lead_on = r.lead_in.unwrap_or(l.lead.is_some() || r.lead_radius.is_some() || r.lead_length.is_some());
    l.lead = if lead_on {
        let old = l.lead.unwrap_or(CamLead::new(op.tool.diameter / 2.0, 0.0));
        let radius = length(cmd, "lead_radius", r.lead_radius.unwrap_or(old.radius), 0.01, 1000.0)?;
        let len = r.lead_length.unwrap_or(old.length);
        if !(len.is_finite() && (0.0..=1000.0).contains(&len)) {
            return Err(bad(cmd, "`lead_length` must be 0 to 1000 mm"));
        }
        let sweep = match r.lead_sweep {
            None => old.sweep,
            Some(a) if (a - 90.0).abs() < 1e-9 => None,
            Some(a) if a.is_finite() && a > 0.0 && a <= 180.0 => Some(a),
            Some(_) => return Err(bad(cmd, "`lead_sweep` must be more than 0 and at most 180 degrees")),
        };
        Some(CamLead { radius, length: len, sweep, perpendicular: r.lead_perpendicular.unwrap_or(old.perpendicular) })
    } else {
        None
    };
    if let Some(m) = &r.high_feed_mode {
        l.high_feed = HighFeedMode::from_id(m).ok_or_else(|| {
            bad(cmd, "`high_feed_mode` must be preserve_rapid, preserve_axial_and_radial, preserve_axial, preserve_radial, preserve_single_axis or always_high_feed")
        })?;
    }
    if let Some(v) = r.allow_rapid_retract {
        l.no_rapid_retract = !v;
    }
    let st = s.world_state()?;
    for (given, slot, what) in [
        (&r.predrill_positions, &mut op.positions.predrill, "predrill_positions"),
        (&r.lead_in_positions, &mut op.positions.lead_in, "lead_in_positions"),
        (&r.exit_positions, &mut op.positions.exit, "exit_positions"),
    ] {
        if let Some(list) = given {
            if list.len() > 100 {
                return Err(bad(cmd, format!("too many `{what}`")));
            }
            *slot = list.iter().map(|v| super::construct::geo_in(s, Some(v), cmd, what, &st)).collect::<Result<_>>()?;
        }
    }
    Ok(())
}

/// The rest of the Passes tab as given, each length and count in range.
fn more_passes(cmd: &str, v: &Value) -> Result<solidcraft_doc::cam::CamMorePasses> {
    let known = [
        "min_cutting_radius",
        "finishing_smoothing",
        "finishing_overlap",
        "lead_end_distance",
        "outer_corner",
        "tangential_extension",
        "preserve_order",
        "both_ways",
        "roughing_smoothing",
        "finishing_step_downs",
        "wall_taper",
        "approach",
        "finish_final_only",
        "no_rough_final",
        "uneven_step_downs",
        "order_by_depth",
        "no_order_by_islands",
        "stock_on_islands",
        "order_by_step",
        "thin_wall",
        "axial_stock",
        "smoothing",
        "feed_optimization",
        "pass_direction",
        "pass_extension",
        "stock_offset",
        "slot_clearing",
        "order_by_area",
        "morphed_spiral",
        "stepover_cusps",
        "leads_all_finishing",
    ];
    let obj = v.as_object().ok_or_else(|| bad(cmd, "`more_passes` must be an object"))?;
    if let Some(k) = obj.keys().find(|k| !known.contains(&k.as_str())) {
        return Err(bad(cmd, format!("`more_passes.{k}` is not a setting")));
    }
    let m: solidcraft_doc::cam::CamMorePasses = serde_json::from_value(v.clone()).map_err(|e| bad(cmd, format!("`more_passes`: {e}")))?;
    for (value, what, hi) in [
        (m.min_cutting_radius, "min_cutting_radius", 1000.0),
        (m.finishing_smoothing, "finishing_smoothing", 10.0),
        (m.finishing_overlap, "finishing_overlap", 1000.0),
        (m.lead_end_distance, "lead_end_distance", 1000.0),
        (m.tangential_extension, "tangential_extension", 1000.0),
        (m.roughing_smoothing, "roughing_smoothing", 10.0),
        (m.stock_on_islands, "stock_on_islands", 1000.0),
        (m.axial_stock, "axial_stock", 1000.0),
        (m.smoothing, "smoothing", 10.0),
        (m.pass_extension, "pass_extension", 1000.0),
        (m.stock_offset, "stock_offset", 1000.0),
        (m.slot_clearing, "slot_clearing", 1000.0),
    ] {
        if let Some(v) = value {
            length(cmd, &format!("more_passes.{what}"), v, 0.0, hi)?;
        }
    }
    if m.pass_direction.is_some_and(|a| !(-360.0..=360.0).contains(&a)) {
        return Err(bad(cmd, "`more_passes.pass_direction` must be -360 to 360 degrees"));
    }
    if m.wall_taper.is_some_and(|a| !(0.0..=89.0).contains(&a)) {
        return Err(bad(cmd, "`more_passes.wall_taper` must be 0 to 89 degrees"));
    }
    if m.finishing_step_downs.is_some_and(|n| n > 50) {
        return Err(bad(cmd, "`more_passes.finishing_step_downs` must be at most 50"));
    }
    if let Some(f) = m.feed_optimization {
        if !(0.0..=180.0).contains(&f.max_angle) {
            return Err(bad(cmd, "`more_passes.feed_optimization.max_angle` must be 0 to 180 degrees"));
        }
        length(cmd, "more_passes.feed_optimization.radius", f.radius, 0.0, 1000.0)?;
        length(cmd, "more_passes.feed_optimization.distance", f.distance, 0.0, 1000.0)?;
        length(cmd, "more_passes.feed_optimization.feed", f.feed, 1.0, 1_000_000.0)?;
    }
    Ok(m)
}

/// The Passes tab's settings, the rest of the Linking tab's and the tool's extra feeds.
fn apply_passes(cmd: &str, op: &mut CamOperation, r: &OperationParams) -> Result<()> {
    // 0 turns a length off.
    let off_or = |what: &str, v: f64| -> Result<Option<f64>> { if v == 0.0 { Ok(None) } else { length(cmd, what, v, 0.0001, 10_000.0).map(Some) } };
    let p = &mut op.passes;
    if let Some(v) = r.tolerance {
        p.tolerance = Some(length(cmd, "tolerance", v, 0.0001, 1.0)?);
    }
    if let Some(c) = &r.compensation {
        p.compensation = match c.as_str() {
            "in_computer" => Compensation::InComputer,
            "off" => Compensation::Off,
            _ => {
                return Err(bad(
                    cmd,
                    "`compensation` must be in_computer or off (compensation in the control needs G41/G42, which the posts don't write)",
                ));
            }
        };
    }
    if r.multiple_depths == Some(false) {
        op.step_down = None;
    }
    if let Some(v) = r.finishing_step_down {
        p.finishing_step_down = off_or("finishing_step_down", v)?;
    }
    let radial = |what: &str, count: Option<u32>, stepover: Option<f64>, old: Option<CamRadialPasses>, min: u32| -> Result<Option<CamRadialPasses>> {
        if count.is_none() && stepover.is_none() {
            return Ok(old);
        }
        let count = count.unwrap_or(old.map_or(min.max(1), |o| o.count));
        if count > 50 {
            return Err(bad(cmd, format!("`{what}_passes` must be at most 50")));
        }
        if count <= min {
            return Ok(None);
        }
        let stepover = stepover.or(old.map(|o| o.stepover)).ok_or_else(|| bad(cmd, format!("`{what}_stepover` is required")))?;
        Ok(Some(CamRadialPasses { count, stepover: length(cmd, &format!("{what}_stepover"), stepover, 0.001, 1000.0)? }))
    };
    p.roughing = radial("roughing", r.roughing_passes, r.roughing_stepover, p.roughing, 0)?;
    p.finishing = radial("finishing", r.finishing_passes, r.finishing_stepover, p.finishing, 1)?;
    if let Some(v) = r.finish_feed {
        p.finish_feed = if v == 0.0 { None } else { Some(length(cmd, "finish_feed", v, 1.0, 1_000_000.0)?) };
    }
    if let Some(v) = r.repeat_finishing {
        p.repeat_finishing = v;
    }
    if let Some(v) = &r.more_passes {
        p.more = more_passes(cmd, v)?;
    }
    let l = &mut op.linking;
    if let Some(kind) = &r.lead_out {
        l.lead_out = match kind.as_str() {
            "same" => CamLeadOut::Same,
            "off" => CamLeadOut::Off,
            "own" => {
                let (old_r, old_l) = match l.lead_out {
                    CamLeadOut::Own { radius, length } => (radius, length),
                    _ => l.lead.map_or((op.tool.diameter / 2.0, 0.0), |x| (x.radius, x.length)),
                };
                let radius = length(cmd, "lead_out_radius", r.lead_out_radius.unwrap_or(old_r), 0.01, 1000.0)?;
                let len = r.lead_out_length.unwrap_or(old_l);
                if !(len.is_finite() && (0.0..=1000.0).contains(&len)) {
                    return Err(bad(cmd, "`lead_out_length` must be 0 to 1000 mm"));
                }
                CamLeadOut::Own { radius, length: len }
            }
            _ => return Err(bad(cmd, "`lead_out` must be same, off or own")),
        };
    }
    if let Some(v) = r.vertical_lead_radius {
        l.vertical_radius = off_or("vertical_lead_radius", v)?;
    }
    if let Some(v) = r.keep_tool_down {
        l.keep_tool_down = v;
    }
    if let Some(t) = &r.transition {
        let found = solidcraft_doc::cam::CamTransition::ALL.iter().find(|x| x.id() == t.as_str());
        l.transition = Some(*found.ok_or_else(|| bad(cmd, "`transition` must be no_contact, straight_line, shortest_path or smooth"))?);
    }
    if let Some(v) = r.extend_before_retract {
        l.extend_before_retract = v;
    }
    if let Some(v) = r.stay_down_distance {
        l.stay_down_distance = Some(length(cmd, "stay_down_distance", v, 0.0, 100_000.0)?);
    }
    for (value, slot, what) in [(r.lift_height, &mut l.lift_height, "lift_height"), (r.safe_distance, &mut l.safe_distance, "safe_distance")] {
        if let Some(v) = value {
            *slot = Some(length(cmd, what, v, 0.0, 1000.0)?);
        }
    }
    let e = &mut op.tool.extra;
    for (value, slot, what) in [
        (r.ramp_feed, &mut e.ramp_feed, "ramp_feed"),
        (r.lead_in_feed, &mut e.lead_in_feed, "lead_in_feed"),
        (r.lead_out_feed, &mut e.lead_out_feed, "lead_out_feed"),
        (r.transition_feed, &mut e.transition_feed, "transition_feed"),
    ] {
        if let Some(v) = value {
            *slot = if v == 0.0 { None } else { Some(length(cmd, what, v, 1.0, 1_000_000.0)?) };
        }
    }
    if let Some(v) = r.ramp_spindle_speed {
        e.ramp_spindle_speed = if v == 0.0 { None } else { Some(length(cmd, "ramp_spindle_speed", v, 1.0, 200_000.0)?) };
    }
    if let Some(c) = &r.coolant {
        if !["", "flood", "mist", "air"].contains(&c.as_str()) {
            return Err(bad(cmd, "`coolant` must be \"\", flood, mist or air"));
        }
        e.coolant = c.clone();
    }
    Ok(())
}

/// A height as given: none for `default`.
fn height(cmd: &str, what: &str, h: &HeightParams) -> Result<Option<Height>> {
    if h.from == "default" {
        return Ok(None);
    }
    let from = HeightFrom::from_id(&h.from).ok_or_else(|| {
        let ids: Vec<&str> = HeightFrom::ALL.iter().map(|h| h.id()).collect();
        bad(cmd, format!("`{what}.from` must be {} or default", ids.join(", ")))
    })?;
    if !h.offset.is_finite() || h.offset.abs() > 10_000.0 {
        return Err(bad(cmd, format!("`{what}.offset` must be -10000 to 10000 mm")));
    }
    Ok(Some(Height { from, offset: h.offset }))
}

/// The profiles `indices` (none: all) of `sketch`, kept by their curves so they follow the sketch.
pub(super) fn profiles_of(s: &Session, cmd: &str, sketch: u64, indices: Option<&[usize]>, axis: [f64; 3]) -> Result<CamProfiles> {
    if sketch == 0 {
        return Ok(CamProfiles { sketch: 0, profiles: ProfileSel::All, chains: Vec::new() });
    }
    let st = s.world_state()?;
    let ss = st.sketches.iter().find(|x| x.feature == sketch).ok_or_else(|| bad(cmd, format!("no sketch {sketch} in the model")))?;
    check_plane(cmd, ss, axis)?;
    let profiles = match indices {
        None => ProfileSel::All,
        Some(indices) => {
            if indices.is_empty() || indices.iter().any(|&i| i >= ss.profiles.len()) {
                return Err(bad(cmd, format!("`profiles` must be indices of the sketch's {} profiles", ss.profiles.len())));
            }
            solidcraft_doc::capture_profile_selection(ss, indices).map_err(|e| bad(cmd, e.to_string()))?
        }
    };
    Ok(CamProfiles { sketch, profiles, chains: Vec::new() })
}

/// Most chains one operation may cut, and most picks in one chain.
const MAX_CHAINS: usize = 500;

/// The chains as given, their picks kept as references that follow the model.
pub(super) fn chains_of(s: &Session, cmd: &str, given: &[crate::schema::cam::ChainParams]) -> Result<Vec<CamChain>> {
    if given.len() > MAX_CHAINS {
        return Err(bad(cmd, "too many chains"));
    }
    let st = s.world_state()?;
    let refs = |what: &str, list: &[Value]| -> Result<Vec<GeoRef>> {
        if list.len() > MAX_CHAINS {
            return Err(bad(cmd, format!("too many {what}")));
        }
        list.iter().map(|v| super::construct::geo_in(s, Some(v), cmd, what, &st)).collect()
    };
    let pick = |name: &str, value: &Option<String>, ids: &[&str]| -> Result<usize> {
        match value {
            None => Ok(0),
            Some(v) => ids.iter().position(|id| id == v).ok_or_else(|| bad(cmd, format!("`{name}` must be {}", ids.join(", ")))),
        }
    };
    let mut out = Vec::new();
    for c in given {
        let loops = ChainLoops::ALL[pick("loops", &c.loops, &["all", "outer", "inner"])?];
        let side = ChainSide::ALL[pick("side", &c.side, &["start_outside", "start_inside", "always_outside", "always_inside"])?];
        let kind = match c.chain.as_str() {
            "face_contours" => {
                let faces = refs("faces", &c.faces)?;
                if faces.is_empty() {
                    return Err(bad(cmd, "face contours need at least one face"));
                }
                CamChainKind::FaceContours { faces, same_plane: c.same_plane.unwrap_or(false), loops, side }
            }
            "chain" => {
                let edges = refs("edges", &c.edges)?;
                if edges.is_empty() {
                    return Err(bad(cmd, "a chain needs at least one edge"));
                }
                let extension = ChainExtension::ALL[pick("extension", &c.extension, &["tangent", "closest_boundary", "parallel"])?];
                let distance = |what: &str, v: Option<f64>| -> Result<f64> { length(cmd, what, v.unwrap_or(0.0), 0.0, 10_000.0) };
                CamChainKind::Chain {
                    edges,
                    open: c.open.unwrap_or(false),
                    reverse: c.reverse.unwrap_or(false),
                    extension,
                    start_extension: distance("start_extension", c.start_extension)?,
                    end_extension: distance("end_extension", c.end_extension)?,
                }
            }
            "silhouette" => {
                if c.bodies.len() > MAX_CHAINS {
                    return Err(bad(cmd, "too many bodies"));
                }
                if let Some(missing) = c.bodies.iter().find(|n| st.bodies.iter().all(|b| b.name != **n)) {
                    return Err(bad(cmd, format!("no body `{missing}` in the model")));
                }
                let tolerance = length(cmd, "tolerance", c.tolerance.unwrap_or(0.01), 0.0001, 10.0)?;
                CamChainKind::Silhouette { bodies: c.bodies.clone(), tolerance, loops, side }
            }
            other => return Err(bad(cmd, format!("`chain` must be face_contours, chain or silhouette, not `{other}`"))),
        };
        out.push(CamChain { name: c.name.clone().unwrap_or_default().trim().chars().take(200).collect(), kind });
    }
    Ok(out)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The sketch plane's normal along `z`: ±1 for a plane the tool looks straight down on.
fn normal_along(ss: &SolvedSketch, z: [f64; 3]) -> f64 {
    let (x, y) = (ss.plane.x, ss.plane.y);
    dot([x.y * y.z - x.z * y.y, x.z * y.x - x.x * y.z, x.x * y.y - x.y * y.x], z)
}

/// A setup's tool axis (work Z) as a model direction.
pub(super) fn tool_axis(setup: &CamSetup) -> [f64; 3] {
    setup.orientation.axes().map_or([0.0, 0.0, 1.0], |a| a[2])
}

fn check_plane(cmd: &str, ss: &SolvedSketch, z: [f64; 3]) -> Result<()> {
    if normal_along(ss, z).abs() < 0.999_999 {
        return Err(bad(
            cmd,
            format!(
                "sketch {} is not square to the setup's tool axis (work Z): a 2D operation cuts outlines on a plane the tool looks down on",
                ss.name
            ),
        ));
    }
    Ok(())
}

// --- the setup in work coordinates -------------------------------------------------------------

/// Where a setup is: its work axes and origin, and its stock and model boxes in work coordinates.
pub(crate) struct Frame {
    /// The work X, Y and Z axes as model directions.
    pub axes: [[f64; 3]; 3],
    /// The work origin (model mm).
    pub origin: [f64; 3],
    /// The stock's box (work mm).
    pub stock: ([f64; 3], [f64; 3]),
    /// The model's box (work mm).
    pub model: ([f64; 3], [f64; 3]),
    /// A cylinder or tube.
    pub round: Option<Round>,
    /// The fixtures' boxes (work mm), by body name.
    pub fixtures: Vec<(String, ([f64; 3], [f64; 3]))>,
}

/// A round stock: its outside radius, its hole's radius, the work axis it runs along (0 X, 1 Y,
/// 2 Z) and where its axis is across the other two ([`Round::across`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Round {
    pub r: f64,
    pub inner: Option<f64>,
    pub axis: usize,
    pub centre: [f64; 2],
}

impl Round {
    /// The work axes across the bar, in the order [`Round::centre`] gives them.
    pub fn across(axis: usize) -> (usize, usize) {
        match axis {
            0 => (1, 2),
            1 => (2, 0),
            _ => (0, 1),
        }
    }

    /// A work point at `a` across the bar (an angle) and `along` it, `r` from its axis.
    fn at(&self, r: f64, a: f64, along: f64) -> [f64; 3] {
        let (i, j) = Round::across(self.axis);
        let mut p = [0.0; 3];
        p[i] = self.centre[0] + r * a.cos();
        p[j] = self.centre[1] + r * a.sin();
        p[self.axis] = along;
        p
    }
}

impl Frame {
    /// The stock's top in work coordinates.
    pub fn stock_top(&self) -> f64 {
        self.stock.1[2]
    }

    pub fn to_work(&self, p: [f64; 3]) -> [f64; 3] {
        let d = [p[0] - self.origin[0], p[1] - self.origin[1], p[2] - self.origin[2]];
        [dot(d, self.axes[0]), dot(d, self.axes[1]), dot(d, self.axes[2])]
    }

    pub fn to_world(&self, w: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|k| self.origin[k] + w[0] * self.axes[0][k] + w[1] * self.axes[1][k] + w[2] * self.axes[2][k])
    }

    /// The stock's box in model coordinates (the work axes are model axes, so it is a box there
    /// too).
    pub fn world_stock_box(&self) -> ([f64; 3], [f64; 3]) {
        let (lo, hi) = self.stock;
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for i in 0..8 {
            let c = [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
            let w = self.to_world(c);
            for k in 0..3 {
                min[k] = min[k].min(w[k]);
                max[k] = max[k].max(w[k]);
            }
        }
        (min, max)
    }

    /// The stock's edges as lines to draw (model mm): a box's twelve edges, or a cylinder's
    /// circles at both ends (and a tube's hole) with four lines along it.
    pub fn stock_outline(&self) -> Vec<Vec<[f64; 3]>> {
        let (lo, hi) = self.stock;
        let mut out = Vec::new();
        match self.round {
            None => {
                for z in [lo[2], hi[2]] {
                    out.push(
                        [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]], [lo[0], lo[1]]]
                            .iter()
                            .map(|p| self.to_world([p[0], p[1], z]))
                            .collect(),
                    );
                }
                for p in [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]] {
                    out.push(vec![self.to_world([p[0], p[1], lo[2]]), self.to_world([p[0], p[1], hi[2]])]);
                }
            }
            Some(round) => {
                let (lo, hi) = (lo[round.axis], hi[round.axis]);
                let circle = |r: f64, along: f64| -> Vec<[f64; 3]> {
                    (0..=48).map(|k| self.to_world(round.at(r, std::f64::consts::TAU * k as f64 / 48.0, along))).collect()
                };
                for along in [lo, hi] {
                    out.push(circle(round.r, along));
                    if let Some(ri) = round.inner {
                        out.push(circle(ri, along));
                    }
                }
                for k in 0..4 {
                    let a = std::f64::consts::FRAC_PI_2 * f64::from(k);
                    out.push(vec![self.to_world(round.at(round.r, a, lo)), self.to_world(round.at(round.r, a, hi))]);
                }
            }
        }
        out
    }
}

impl Frame {
    /// The stock's faces to shade (model mm), each a convex polygon: a box's six sides, or a
    /// cylinder's ends and the strips round it (a tube: the strips only, outside and in).
    pub fn stock_faces(&self) -> Vec<Vec<[f64; 3]>> {
        let (lo, hi) = self.stock;
        let w = |x: f64, y: f64, z: f64| self.to_world([x, y, z]);
        match self.round {
            None => vec![
                vec![w(lo[0], lo[1], lo[2]), w(hi[0], lo[1], lo[2]), w(hi[0], hi[1], lo[2]), w(lo[0], hi[1], lo[2])],
                vec![w(lo[0], lo[1], hi[2]), w(hi[0], lo[1], hi[2]), w(hi[0], hi[1], hi[2]), w(lo[0], hi[1], hi[2])],
                vec![w(lo[0], lo[1], lo[2]), w(hi[0], lo[1], lo[2]), w(hi[0], lo[1], hi[2]), w(lo[0], lo[1], hi[2])],
                vec![w(lo[0], hi[1], lo[2]), w(hi[0], hi[1], lo[2]), w(hi[0], hi[1], hi[2]), w(lo[0], hi[1], hi[2])],
                vec![w(lo[0], lo[1], lo[2]), w(lo[0], hi[1], lo[2]), w(lo[0], hi[1], hi[2]), w(lo[0], lo[1], hi[2])],
                vec![w(hi[0], lo[1], lo[2]), w(hi[0], hi[1], lo[2]), w(hi[0], hi[1], hi[2]), w(hi[0], lo[1], hi[2])],
            ],
            Some(round) => {
                const N: usize = 48;
                let (lo, hi) = (lo[round.axis], hi[round.axis]);
                let at = |r: f64, k: usize, along: f64| self.to_world(round.at(r, std::f64::consts::TAU * k as f64 / N as f64, along));
                let mut faces = Vec::new();
                for radius in std::iter::once(round.r).chain(round.inner) {
                    for k in 0..N {
                        faces.push(vec![at(radius, k, lo), at(radius, k + 1, lo), at(radius, k + 1, hi), at(radius, k, hi)]);
                    }
                }
                if round.inner.is_none() {
                    for along in [lo, hi] {
                        faces.push((0..N).map(|k| at(round.r, k, along)).collect());
                    }
                }
                faces
            }
        }
    }
}

/// The box round `b` (model mm) in axes `axes`, not moved.
fn turned_box(axes: &[[f64; 3]; 3], min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for i in 0..8 {
        let c = [if i & 1 == 0 { min[0] } else { max[0] }, if i & 2 == 0 { min[1] } else { max[1] }, if i & 4 == 0 { min[2] } else { max[2] }];
        for k in 0..3 {
            let v = dot(c, axes[k]);
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    (lo, hi)
}

pub(crate) fn frame(s: &Session, cmd: &str, setup: &CamSetup) -> Result<Frame> {
    // Fabrication: a cutting setup on an Arrange's sheet (`cam_cutting`).
    if setup.cutting.as_ref().is_some_and(|c| c.arrange != 0) {
        return super::cam_cutting::sheet_frame(s, cmd, setup);
    }
    frame_at(s, cmd, setup, 0)
}

pub(super) fn frame_at(s: &Session, cmd: &str, setup: &CamSetup, depth: usize) -> Result<Frame> {
    if depth > MAX_SETUPS {
        return Err(bad(cmd, "the setups' stock comes from each other in a loop"));
    }
    let (axes, fixed_origin) = work_axes(s, cmd, setup)?;
    let st = s.world_state()?;
    let stock_body = if setup.stock.mode.from_body() { setup.stock.body.as_str() } else { "" };
    let BodyBoxes { model, stock_solid, fixtures, left_out } = body_boxes(s, setup, &axes)?;
    let (mlo, mhi) = model.ok_or_else(|| {
        let what = match (st.bodies.len(), left_out.is_empty()) {
            (0, _) => "the design has no bodies yet".to_string(),
            (_, true) => format!("every body is the stock ({stock_body}) or a fixture"),
            (_, false) => format!("left out: {}", left_out.join(", ")),
        };
        if setup.bodies.is_empty() {
            bad(cmd, format!("the setup has no body to machine ({what}): show a body, or pick the setup's model bodies"))
        } else {
            bad(cmd, format!("the setup has no body to machine ({what}; picked: {})", setup.bodies.join(", ")))
        }
    })?;
    let sp = &setup.stock;
    let up = |v: f64| if sp.round_up > 0.0 { (v / sp.round_up - 1e-9).ceil() * sp.round_up } else { v };
    let mut round = None;
    let (slo, shi) = match sp.mode {
        StockMode::RelativeBox => {
            let (side, top, bottom) = match sp.offset_mode {
                StockOffsetMode::SidesAndTopBottom => (sp.side, sp.top, sp.bottom),
                StockOffsetMode::TopBottom => (0.0, sp.top, sp.bottom),
                StockOffsetMode::None => (0.0, 0.0, 0.0),
            };
            let mut lo = [mlo[0] - side, mlo[1] - side, mlo[2] - bottom];
            let mut hi = [mhi[0] + side, mhi[1] + side, mhi[2] + top];
            // Rounding up grows X and Y evenly round the model, Z on the top.
            for k in 0..3 {
                let extra = up(hi[k] - lo[k]) - (hi[k] - lo[k]);
                if k == 2 {
                    hi[k] += extra;
                } else {
                    lo[k] -= extra / 2.0;
                    hi[k] += extra / 2.0;
                }
            }
            (lo, hi)
        }
        StockMode::FixedBox => {
            let size = sp.size.ok_or_else(|| bad(cmd, "the fixed box has no size"))?.map(up);
            let position = positions(sp);
            let mut lo = [0.0; 3];
            let mut hi = [0.0; 3];
            for k in 0..3 {
                (lo[k], hi[k]) = place(mlo[k], mhi[k], size[k], position[k]);
            }
            if sp.ground {
                // The design's origin is work 0 before the origin is placed.
                (lo[2], hi[2]) = (0.0, size[2]);
            }
            (lo, hi)
        }
        mode if mode.is_round() => {
            let axis = match &sp.axis {
                Some(g) => {
                    let d = pick_direction(s, cmd, "stock_axis", g)?;
                    (0..3).find(|&k| dot(d, axes[k]).abs() > 0.999_999).ok_or_else(|| bad(cmd, "the stock's axis must run along work X, Y or Z"))?
                }
                None => 2,
            };
            let (i, j) = Round::across(axis);
            let centre = [(mlo[i] + mhi[i]) / 2.0, (mlo[j] + mhi[j]) / 2.0];
            let fitted = cam::plane::length(mhi[i] - mlo[i], mhi[j] - mlo[j]) / 2.0;
            let model_length = mhi[axis] - mlo[axis];
            let relative = matches!(mode, StockMode::RelativeCylinder | StockMode::RelativeTube);
            let r = match (relative, sp.diameter) {
                (false, Some(d)) => up(d) / 2.0,
                _ => up(2.0 * (fitted + sp.side)) / 2.0,
            };
            let (lo, hi) = match (relative, sp.height) {
                // Along its axis, wherever that runs: the position's Z.
                (false, Some(h)) => place(mlo[axis], mhi[axis], up(h), positions(sp)[2]),
                _ => {
                    let length = model_length + sp.top + sp.bottom;
                    (mlo[axis] - sp.bottom, mlo[axis] - sp.bottom + up(length))
                }
            };
            let inner = if mode.is_tube() { sp.inner_diameter.map(|d| d / 2.0) } else { None };
            if inner.is_some_and(|ri| ri >= r) {
                return Err(bad(cmd, "the tube's hole is not smaller than its outside"));
            }
            round = Some(Round { r, inner, axis, centre });
            let mut slo = [0.0; 3];
            let mut shi = [0.0; 3];
            (slo[i], shi[i]) = (centre[0] - r, centre[0] + r);
            (slo[j], shi[j]) = (centre[1] - r, centre[1] + r);
            (slo[axis], shi[axis]) = (lo, hi);
            (slo, shi)
        }
        StockMode::FromPrecedingSetup => {
            let setups = &s.doc.cam.setups;
            let before = match setups.iter().position(|x| x.id == setup.id) {
                Some(i) => i.checked_sub(1).and_then(|i| setups.get(i)),
                None => setups.last(),
            };
            let before = before.ok_or_else(|| bad(cmd, "there is no setup before this one to take the stock from"))?;
            let prev = frame_at(s, cmd, before, depth + 1)?;
            let (plo, phi) = prev.stock;
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for c in 0..8 {
                let w = prev.to_world([
                    if c & 1 == 0 { plo[0] } else { phi[0] },
                    if c & 2 == 0 { plo[1] } else { phi[1] },
                    if c & 4 == 0 { plo[2] } else { phi[2] },
                ]);
                for k in 0..3 {
                    lo[k] = lo[k].min(dot(w, axes[k]));
                    hi[k] = hi[k].max(dot(w, axes[k]));
                }
            }
            (lo, hi)
        }
        _ => stock_solid.ok_or_else(|| bad(cmd, format!("the stock body {} is not in the model", sp.body)))?,
    };
    let origin_w = match (fixed_origin, setup.origin_on) {
        (Some(o), _) => [dot(o, axes[0]), dot(o, axes[1]), dot(o, axes[2])],
        (None, OriginOn::Stock) => setup.origin.on(slo, shi),
        (None, OriginOn::Model) => setup.origin.on(mlo, mhi),
        (None, OriginOn::ModelOrigin) => [0.0; 3],
        (None, OriginOn::Point) => {
            let p = match &setup.origin_pick {
                Some(g) => picked_origin(s, cmd, g)?,
                None => setup.origin_point.as_ref().ok_or_else(|| bad(cmd, "the setup's origin point is not picked"))?.point,
            };
            [dot(p, axes[0]), dot(p, axes[1]), dot(p, axes[2])]
        }
    };
    let shift = |p: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| p[k] - origin_w[k]) };
    let origin = std::array::from_fn(|k| origin_w[0] * axes[0][k] + origin_w[1] * axes[1][k] + origin_w[2] * axes[2][k]);
    let round = round.map(|r: Round| {
        let (i, j) = Round::across(r.axis);
        Round { centre: [r.centre[0] - origin_w[i], r.centre[1] - origin_w[j]], ..r }
    });
    Ok(Frame {
        axes,
        origin,
        stock: (shift(slo), shift(shi)),
        model: (shift(mlo), shift(mhi)),
        round,
        fixtures: fixtures.into_iter().map(|(n, (lo, hi))| (n, (shift(lo), shift(hi)))).collect(),
    })
}

/// The setup's bodies' exact boxes in the work axes `axes` (work mm, measured from the model's
/// origin): the model's, the stock body's and each fixture's, and what kept each other body out.
pub(super) struct BodyBoxes {
    pub model: Option<([f64; 3], [f64; 3])>,
    pub stock_solid: Option<([f64; 3], [f64; 3])>,
    pub fixtures: Vec<(String, ([f64; 3], [f64; 3]))>,
    pub left_out: Vec<String>,
}

pub(super) fn body_boxes(s: &Session, setup: &CamSetup, axes: &[[f64; 3]; 3]) -> Result<BodyBoxes> {
    let st = s.world_state()?;
    let stock_body = if setup.stock.mode.from_body() { setup.stock.body.as_str() } else { "" };
    let mut model: Option<([f64; 3], [f64; 3])> = None;
    let mut stock_solid: Option<([f64; 3], [f64; 3])> = None;
    let mut fixtures = Vec::new();
    let square = axes.iter().all(|a| a.iter().all(|v| v.abs() < 1e-12 || (v.abs() - 1.0).abs() < 1e-12));
    // What kept each body out of the model, to say why when none is left.
    let mut left_out: Vec<String> = Vec::new();
    for body in &st.bodies {
        let is_stock = !stock_body.is_empty() && body.name == stock_body;
        let is_fixture = setup.fixtures.contains(&body.name);
        // A stock body is the model too only when picked as such.
        let in_model =
            !is_fixture && if setup.bodies.is_empty() { !is_stock && s.body_visible(&body.name) } else { setup.bodies.contains(&body.name) };
        if !in_model && !is_stock && !is_fixture {
            let why = if setup.bodies.is_empty() { "hidden" } else { "not picked" };
            left_out.push(format!("{} ({why})", body.name));
            continue;
        }
        let Some(tb) = work_box(&body.body, axes, square) else {
            left_out.push(format!("{} (its size could not be read)", body.name));
            continue;
        };
        if is_fixture {
            fixtures.push((body.name.to_string(), tb));
            continue;
        }
        let grow = |slot: &mut Option<([f64; 3], [f64; 3])>| {
            *slot = Some(match *slot {
                None => tb,
                Some((lo, hi)) => (std::array::from_fn(|k| lo[k].min(tb.0[k])), std::array::from_fn(|k| hi[k].max(tb.1[k]))),
            });
        };
        if is_stock {
            grow(&mut stock_solid);
        }
        if in_model {
            grow(&mut model);
        }
    }
    // The stock solid is the only body there is: it is the model as well (its faces are cut
    // where the operations say), rather than no model at all.
    if model.is_none()
        && setup.bodies.is_empty()
        && stock_solid.is_some()
        && st.bodies.iter().all(|b| b.name == stock_body || setup.fixtures.contains(&b.name))
    {
        model = stock_solid;
    }
    Ok(BodyBoxes { model, stock_solid, fixtures, left_out })
}

/// A body's exact box in the work axes (work mm, the origin not placed yet). Work axes along the
/// model's take the model box as it is; turned ones turn the body first.
fn work_box(body: &solidcraft_kernel::Body, axes: &[[f64; 3]; 3], square: bool) -> Option<([f64; 3], [f64; 3])> {
    let tb = if square {
        let b = body.exact_bounds().ok()?;
        turned_box(axes, [b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z])
    } else {
        // Into work axes: work coordinate k is the model point's dot with axis k.
        let m = [
            [axes[0][0], axes[1][0], axes[2][0], 0.0],
            [axes[0][1], axes[1][1], axes[2][1], 0.0],
            [axes[0][2], axes[1][2], axes[2][2], 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let b = solidcraft_kernel::transform_matrix(body, m).ok()?.exact_bounds().ok()?;
        ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z])
    };
    tb.0.iter().chain(&tb.1).all(|v| v.is_finite()).then_some(tb)
}

/// Where the model sits in a fixed stock along each work axis; older designs: centred in X and
/// Y, the top offset under the stock's top.
fn positions(sp: &solidcraft_doc::cam::Stock) -> [StockPosition; 3] {
    sp.position.unwrap_or([StockPosition::Centre, StockPosition::Centre, StockPosition::High(sp.top)])
}

/// A fixed stock `size` long round the model's `lo`..`hi` along one axis.
fn place(lo: f64, hi: f64, size: f64, at: StockPosition) -> (f64, f64) {
    match at {
        StockPosition::Centre => {
            let c = (lo + hi) / 2.0;
            (c - size / 2.0, c + size / 2.0)
        }
        StockPosition::Low(o) => (lo - o, lo - o + size),
        StockPosition::High(o) => (hi + o - size, hi + o),
    }
}

/// Where a picked position is: on an edge or face, the point clicked on it; a vertex, sketch
/// point or other point, the point itself.
fn position_point(s: &Session, cmd: &str, g: &GeoRef) -> Result<[f64; 3]> {
    match g {
        GeoRef::Edge { at, .. } | GeoRef::Face { at, .. } | GeoRef::Vertex { at, .. } => Ok([at.x, at.y, at.z]),
        _ => picked_origin(s, cmd, g),
    }
}

/// The point a picked origin stands for (`solidcraft_doc::construct::picked_origin_in`).
pub(super) fn picked_origin(s: &Session, cmd: &str, g: &GeoRef) -> Result<[f64; 3]> {
    let st = s.world_state()?;
    let (vals, _) = s.doc.param_values();
    let p = solidcraft_doc::construct::picked_origin_in(&s.doc, &vals, &st, g).map_err(|e| bad(cmd, format!("`origin_pick`: {e}")))?;
    Ok([p.x, p.y, p.z])
}

/// The direction a pick gives: a flat face's outward normal, a round face's or a circle's axis,
/// a straight edge's line, a world or construction axis.
fn pick_direction(s: &Session, cmd: &str, what: &str, g: &GeoRef) -> Result<[f64; 3]> {
    let st = s.world_state()?;
    let v = |d: [f64; 3]| -> Result<[f64; 3]> {
        let n = dot(d, d).sqrt();
        if n.is_finite() && n > 1e-12 { Ok(d.map(|c| c / n)) } else { Err(bad(cmd, format!("`{what}`: the pick has no direction"))) }
    };
    if let GeoRef::World { axis } = g {
        return match axis.to_ascii_uppercase().as_str() {
            "X" => Ok([1.0, 0.0, 0.0]),
            "Y" => Ok([0.0, 1.0, 0.0]),
            "Z" => Ok([0.0, 0.0, 1.0]),
            _ => Err(bad(cmd, format!("`{what}`: no axis {axis}"))),
        };
    }
    if let GeoRef::Face { at, name, body } = g
        && let Ok(Some((_, n, _))) = solidcraft_doc::construct::coil_end_face_on(&st, *at, name, body)
    {
        return v([n.x, n.y, n.z]);
    }
    let (_, d) = solidcraft_doc::construct::model_axis_in(Some(&s.doc), &st, g, 0).map_err(|e| bad(cmd, format!("`{what}`: {e}")))?;
    v([d.x, d.y, d.z])
}

/// The setup's work X, Y and Z axes (model directions), and the origin a coordinate system
/// places.
fn work_axes(s: &Session, cmd: &str, setup: &CamSetup) -> Result<([[f64; 3]; 3], Option<[f64; 3]>)> {
    let Some(wcs) = setup.wcs.as_ref().filter(|w| w.mode != WcsMode::Model) else {
        return setup.orientation.axes().map(|a| (a, None)).ok_or_else(|| bad(cmd, "the setup's work X axis is along its Z axis"));
    };
    let unit = |d: [f64; 3]| -> Option<[f64; 3]> {
        let n = dot(d, d).sqrt();
        (n.is_finite() && n > 1e-9).then(|| d.map(|c| c / n))
    };
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    // `b` made square to the unit `a`.
    let square_to = |a: [f64; 3], b: [f64; 3]| -> Option<[f64; 3]> {
        let k = dot(a, b);
        unit([b[0] - k * a[0], b[1] - k * a[1], b[2] - k * a[2]])
    };
    let model = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    if wcs.mode == WcsMode::CoordinateSystem {
        let m = if wcs.placement.is_empty() {
            solidcraft_doc::IDENTITY
        } else {
            s.placed_document()
                .path_placement(&wcs.placement)
                .map(|(_, m)| m)
                .ok_or_else(|| bad(cmd, "the setup's coordinate system component is no longer in the design"))?
        };
        let bad_frame = || bad(cmd, "the coordinate system's axes are not usable");
        let z = unit([m[2][0], m[2][1], m[2][2]]).ok_or_else(bad_frame)?;
        let x = square_to(z, [m[0][0], m[0][1], m[0][2]]).ok_or_else(bad_frame)?;
        return Ok(([x, cross(z, x), z], Some([m[3][0], m[3][1], m[3][2]])));
    }
    let Some((a, b)) = wcs.mode.picked_axes() else { return Ok((model, None)) };
    let flip = |d: [f64; 3], on: bool| if on { d.map(|c| -c) } else { d };
    let first = flip(
        match &wcs.first {
            Some(g) => pick_direction(s, cmd, "wcs_first", g)?,
            None => model[a],
        },
        wcs.flip_first,
    );
    let second = match &wcs.second {
        Some(g) => pick_direction(s, cmd, "wcs_second", g)?,
        // Not picked yet: the model's axis, or the next one when that runs along the first.
        None if dot(model[b], first).abs() < 0.999 => model[b],
        None => model[(b + 1) % 3],
    };
    let second =
        square_to(first, flip(second, wcs.flip_second)).ok_or_else(|| bad(cmd, "the setup's second axis runs along its first: pick another"))?;
    let axes = match (a, b) {
        (2, 0) => [second, cross(first, second), first],
        (2, _) => [cross(second, first), second, first],
        _ => [first, second, cross(first, second)],
    };
    Ok((axes, None))
}

/// The regions of `geometry`, in the setup's work coordinates (X and Y): the sketch's profiles,
/// then the closed outlines picked on the model, grouped into regions with their islands.
pub(super) fn regions(s: &Session, cmd: &str, frame: &Frame, geometry: &CamProfiles, tolerance: f64) -> Result<Vec<cam::Region>> {
    let mut out = sketch_regions(s, cmd, frame, geometry, tolerance)?;
    let mut loops = Vec::new();
    for chain in &geometry.chains {
        if matches!(chain.kind, solidcraft_doc::cam::CamChainKind::Chain { open: true, .. }) {
            return Err(bad(cmd, "an open chain bounds nothing to clear: make it closed"));
        }
        loops.extend(super::cam_chains::chain_loops(s, cmd, frame, chain, tolerance, super::cam_chains::OpenCut { offset: 0.0 })?);
    }
    out.extend(super::cam_chains::regions_of(&loops));
    if out.is_empty() {
        return Err(bad(cmd, "pick a sketch's profiles or outlines on the model to cut"));
    }
    Ok(out)
}

fn sketch_regions(s: &Session, cmd: &str, frame: &Frame, geometry: &CamProfiles, tolerance: f64) -> Result<Vec<cam::Region>> {
    if geometry.sketch == 0 {
        return Ok(Vec::new());
    }
    let st = s.world_state()?;
    let ss =
        st.sketches.iter().find(|x| x.feature == geometry.sketch).ok_or_else(|| bad(cmd, format!("no sketch {} in the model", geometry.sketch)))?;
    check_plane(cmd, ss, frame.axes[2])?;
    let picked = solidcraft_doc::select_profiles(ss, &geometry.profiles).map_err(|e| bad(cmd, e.to_string()))?;
    Ok(picked
        .iter()
        .map(|r| {
            let holes: Vec<&[_]> = r.holes.iter().map(|h| h.segs.as_slice()).collect();
            region_in(&ss.plane, frame, &r.outer.segs, &holes, tolerance)
        })
        .collect())
}

pub(super) fn region_in<S: Seg2Geom + Seg2ArcFit>(plane: &Plane, frame: &Frame, outer: &[S], holes: &[&[S]], tolerance: f64) -> cam::Region {
    let outer = contour_in(plane, frame, outer, tolerance);
    let outer = if outer.is_ccw() { outer } else { outer.reversed() };
    let islands = holes
        .iter()
        .map(|h| {
            let c = contour_in(plane, frame, h, tolerance);
            if c.is_ccw() { c.reversed() } else { c }
        })
        .collect();
    cam::Region::new(outer, islands)
}

/// A point of the sketch's plane in work X and Y.
fn work_xy(plane: &Plane, frame: &Frame, u: f64, v: f64) -> [f64; 2] {
    let w = [
        plane.origin.x + plane.x.x * u + plane.y.x * v,
        plane.origin.y + plane.x.y * u + plane.y.y * v,
        plane.origin.z + plane.x.z * u + plane.y.z * v,
    ];
    let p = frame.to_work(w);
    [p[0], p[1]]
}

/// A loop of pieces in the sketch's plane as a closed contour in work X and Y. A line is a vertex
/// at its start; an arc is four vertices with the bulge of each quarter (`2 h / c`, from the
/// quarter's chord `c` and how far its middle stands off it, `h`), so no piece passes a half turn;
/// any other curve is short lines along it (the CAM engine cuts lines and arcs).
pub(super) fn contour_in<S: Seg2Geom + Seg2ArcFit>(plane: &Plane, frame: &Frame, segs: &[S], tolerance: f64) -> cam::Contour {
    let at = |p: [f64; 2]| work_xy(plane, frame, p[0], p[1]);
    let xy = |seg: &S, t: f64| {
        let p = seg.point_at(t);
        at([p.x, p.y])
    };
    // The bulge of the arc through a, m (its middle) and b: positive counter-clockwise seen from +Z.
    let bulge = |a: [f64; 2], m: [f64; 2], b: [f64; 2]| {
        let (cx, cy) = (b[0] - a[0], b[1] - a[1]);
        let c = cam::plane::length(cx, cy);
        if c < 1e-12 {
            return 0.0;
        }
        // The middle stands to the right of the chord for a counter-clockwise arc.
        let h = ((m[0] - a[0]) * cy - (m[1] - a[1]) * cx) / c;
        2.0 * h / c
    };
    let mut vertices = Vec::new();
    for seg in segs {
        if seg.is_line_or_arc() {
            let (a, m, b) = (xy(seg, 0.0), xy(seg, 0.5), xy(seg, 1.0));
            let closed = cam::plane::length(a[0] - b[0], a[1] - b[1]) < 1e-9;
            if !closed && bulge(a, m, b).abs() < 1e-12 {
                vertices.push(cam::Vertex::new(a[0], a[1], 0.0));
                continue;
            }
            for k in 0..4 {
                let t = k as f64 / 4.0;
                let (p, q, r) = (xy(seg, t), xy(seg, t + 0.125), xy(seg, t + 0.25));
                vertices.push(cam::Vertex::new(p[0], p[1], bulge(p, q, r)));
            }
        } else {
            // A spline: straight pieces, halved until each strays at most `tolerance` from the
            // curve at its middle (at least 8, at most 4096).
            let mut ts = vec![0.0, 1.0];
            for _ in 0..12 {
                let mut next = vec![ts[0]];
                let mut split = false;
                for w in ts.windows(2) {
                    let (a, b) = (xy(seg, w[0]), xy(seg, w[1]));
                    let m = xy(seg, (w[0] + w[1]) / 2.0);
                    let chord = cam::plane::length(b[0] - a[0], b[1] - a[1]);
                    let off = if chord < 1e-12 {
                        cam::plane::length(m[0] - a[0], m[1] - a[1])
                    } else {
                        ((m[0] - a[0]) * (b[1] - a[1]) - (m[1] - a[1]) * (b[0] - a[0])).abs() / chord
                    };
                    if off > tolerance || ts.len() < 9 {
                        next.push((w[0] + w[1]) / 2.0);
                        split = true;
                    }
                    next.push(w[1]);
                }
                ts = next;
                if !split {
                    break;
                }
            }
            for &t in &ts[..ts.len() - 1] {
                let p = xy(seg, t);
                vertices.push(cam::Vertex::new(p[0], p[1], 0.0));
            }
        }
    }
    cam::Contour { vertices, closed: true }
}

/// The centres of `sketch`'s circles (profiles that are one full circle), in work X and Y.
/// The holes of a setup's model (MitCad's hole selection, `cad_geom::cam_holes`): the
/// cylindrical faces of its bodies whose axis lies along the work Z and whose material is
/// outside them, coaxial walls that meet end to end one hole. Exact faces, never a mesh.
fn setup_holes(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame) -> Result<Vec<cad_geom::cam_holes::Hole>> {
    use cad_geom::cam_holes as ch;
    let _ = cmd;
    let st = s.world_state()?;
    let wf = ch::WorkFrame { origin: frame.origin, axes: frame.axes };
    let stock_body = if setup.stock.mode.from_body() { setup.stock.body.as_str() } else { "" };
    let mut walls = Vec::new();
    for body in &st.bodies {
        let is_stock = !stock_body.is_empty() && body.name == stock_body;
        let in_model = !is_stock
            && !setup.fixtures.contains(&body.name)
            && if setup.bodies.is_empty() { s.body_visible(&body.name) } else { setup.bodies.contains(&body.name) };
        if !in_model {
            continue;
        }
        let Some(boxes) = body.body.face_boxes() else { continue };
        for (f, bounds) in boxes.iter().enumerate() {
            if walls.len() >= 100_000 {
                break;
            }
            let surface = solidcraft_kernel::guard("cam hole face", || Ok(solidcraft_kernel::face_surface(&body.body, f))).ok().flatten();
            let Some(solidcraft_kernel::FaceSurface::Cylinder { origin, axis, radius }) = surface else { continue };
            let face = ch::CylinderFace { origin, axis, radius, bounds: *bounds };
            let Some(wall) = ch::wall(&wf, &face) else { continue };
            let Some((at, out)) = ch::probe(&face) else { continue };
            if let Ok(Some(normal)) = body.body.face_normal_at(f, at)
                && ch::is_hole(out, normal)
            {
                walls.push(wall);
            }
        }
    }
    Ok(ch::holes(&walls))
}

/// The model's holes of `diameter` (mm, within a thousandth).
fn picked_holes(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, diameter: f64) -> Result<Vec<cad_geom::cam_holes::Hole>> {
    let found: Vec<_> =
        setup_holes(s, cmd, setup, frame)?.into_iter().filter(|h| (h.diameter - diameter).abs() <= cad_geom::cam_holes::SAME).collect();
    if found.is_empty() {
        return Err(bad(cmd, format!("the setup's model has no hole {diameter} mm across")));
    }
    Ok(found)
}

/// `cam.holes`: the holes hole selection finds, and their groups by diameter.
fn holes_found(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.holes";
    let r: HolesParams = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let frame = frame(s, CMD, &setup)?;
    let holes = setup_holes(s, CMD, &setup, &frame)?;
    let bottom = frame.model.0[2];
    let mut groups: Vec<(f64, usize, f64)> = Vec::new();
    let list: Vec<Value> = holes
        .iter()
        .map(|h| {
            let depth = frame.stock_top() - h.bottom;
            match groups.iter_mut().find(|g| (g.0 - h.diameter).abs() <= cad_geom::cam_holes::SAME) {
                Some(g) => {
                    g.1 += 1;
                    g.2 = g.2.max(depth);
                }
                None => groups.push((h.diameter, 1, depth)),
            }
            json!({
                "center": h.center, "diameter": h.diameter, "top": h.top, "bottom": h.bottom, "depth": depth,
                "through": (h.bottom - bottom).abs() < 1e-3, "steps": h.steps,
            })
        })
        .collect();
    groups.sort_by(|a, b| a.0.total_cmp(&b.0));
    let groups: Vec<Value> = groups.iter().map(|g| json!({ "diameter": g.0, "count": g.1, "deepest": g.2 })).collect();
    Ok(json!({ "holes": list, "groups": groups }))
}

/// A sketch's circles in work X and Y, each with its diameter: the profiles that are one whole
/// circle.
fn circles_of(s: &Session, cmd: &str, frame: &Frame, sketch: u64) -> Result<Vec<cam::ops::Circle>> {
    let st = s.world_state()?;
    let ss = st.sketches.iter().find(|x| x.feature == sketch).ok_or_else(|| bad(cmd, format!("no sketch {sketch} in the model")))?;
    check_plane(cmd, ss, frame.axes[2])?;
    let mut out: Vec<cam::ops::Circle> = Vec::new();
    for profile in &ss.profiles {
        if let [cad_values::Seg2::Arc { center, radius, sweep, .. }] = profile.region.outer.segs.as_slice()
            && (sweep.abs() - std::f64::consts::TAU).abs() < 1e-9
        {
            let at = work_xy(&ss.plane, frame, center.x, center.y);
            let diameter = 2.0 * radius;
            let same =
                |q: &cam::ops::Circle| cam::plane::length(q.center[0] - at[0], q.center[1] - at[1]) < 1e-6 && (q.diameter - diameter).abs() < 1e-6;
            if !out.iter().any(same) {
                out.push(cam::ops::Circle { center: at, diameter });
            }
        }
    }
    if out.is_empty() {
        return Err(bad(cmd, format!("sketch {} has no circle", ss.name)));
    }
    Ok(out)
}

/// The outlines an operation cuts, closed and open: its sketch's profiles (their outer loops and
/// islands) and the chains picked on the model, as they lie.
fn outlines_of(s: &Session, cmd: &str, frame: &Frame, geometry: &CamProfiles, tolerance: f64) -> Result<Vec<cam::Contour>> {
    let mut out: Vec<cam::Contour> =
        sketch_regions(s, cmd, frame, geometry, tolerance)?.into_iter().flat_map(|r| std::iter::once(r.outer).chain(r.islands)).collect();
    for chain in &geometry.chains {
        let loops = super::cam_chains::chain_loops(s, cmd, frame, chain, tolerance, super::cam_chains::OpenCut { offset: 0.0 })?;
        out.extend(loops.into_iter().map(|l| l.contour));
    }
    if out.is_empty() {
        return Err(bad(cmd, "pick a sketch's profiles or outlines on the model to cut"));
    }
    Ok(out)
}

fn circle_centres(s: &Session, cmd: &str, frame: &Frame, sketch: u64) -> Result<Vec<[f64; 2]>> {
    let st = s.world_state()?;
    let ss = st.sketches.iter().find(|x| x.feature == sketch).ok_or_else(|| bad(cmd, format!("no sketch {sketch} in the model")))?;
    check_plane(cmd, ss, frame.axes[2])?;
    let mut out: Vec<[f64; 2]> = Vec::new();
    for profile in &ss.profiles {
        // A circle: one line-or-arc piece that comes back to its start.
        if let [seg] = profile.region.outer.segs.as_slice()
            && seg.is_line_or_arc()
        {
            let (a, h) = (seg.point_at(0.0), seg.point_at(0.5));
            let e = seg.point_at(1.0);
            if cam::plane::length(a.x - e.x, a.y - e.y) > 1e-9 {
                continue;
            }
            let p = work_xy(&ss.plane, frame, (a.x + h.x) / 2.0, (a.y + h.y) / 2.0);
            if !out.iter().any(|q| cam::plane::length(q[0] - p[0], q[1] - p[1]) < 1e-6) {
                out.push(p);
            }
        }
    }
    if out.is_empty() {
        return Err(bad(cmd, format!("sketch {} has no circle to drill", ss.name)));
    }
    Ok(out)
}

// --- toolpaths ---------------------------------------------------------------------------------

/// An operation's heights in work Z: (clearance and retract, top, bottom). Each one the
/// operation leaves out is the setup's (clearance and retract over the stock's top), the stock's
/// top, or the depth under it (a face: down to the model's top).
/// The feed height (the last) is where rapids down stop: the retract height when it is left out.
pub(crate) fn resolve_heights(
    s: &Session,
    cmd: &str,
    setup: &CamSetup,
    frame: &Frame,
    op: &CamOperation,
) -> Result<(cam::ops::Heights, f64, f64, f64)> {
    let stock_top = frame.stock_top();
    let sketch = match (op.kind.geometry(), op.kind.circles_sketch()) {
        (Some(geometry), _) => Some(geometry.sketch).filter(|id| *id != 0),
        (None, Some(sketch)) => Some(sketch).filter(|id| *id != 0),
        (None, None) => None,
    };
    // Without a sketch, the selected contours' height: where the first chain's first pick is
    // (a silhouette: the model's bottom), or the model's top while nothing is picked.
    let contours_z = || -> f64 {
        let chains = op.kind.geometry().map_or(&[][..], |g| g.chains.as_slice());
        let at = chains.first().and_then(|c| match &c.kind {
            solidcraft_doc::cam::CamChainKind::FaceContours { faces: refs, .. } | solidcraft_doc::cam::CamChainKind::Chain { edges: refs, .. } => {
                refs.first().and_then(|g| match g {
                    GeoRef::Face { at, .. } | GeoRef::Edge { at, .. } => Some(frame.to_work([at.x, at.y, at.z])[2]),
                    _ => None,
                })
            }
            solidcraft_doc::cam::CamChainKind::Silhouette { .. } => Some(frame.model.0[2]),
        });
        at.unwrap_or(frame.model.1[2])
    };
    let by_depth_of = |top_z: f64| -> f64 {
        match &op.kind {
            CamOperationKind::Face { depth, .. } => depth.map_or(frame.model.1[2], |d| stock_top - d),
            // A cut through the sheet: its bottom.
            CamOperationKind::ProfileCut { .. } => frame.stock.0[2],
            // A chamfer goes as deep below its top as its width and the tool's cone take the tip.
            CamOperationKind::Chamfer { .. } => top_z - chamfer_depth(op),
            CamOperationKind::Contour { depth, .. }
            | CamOperationKind::Pocket { depth, .. }
            | CamOperationKind::Adaptive { depth, .. }
            | CamOperationKind::Drill { depth, .. }
            | CamOperationKind::Bore { depth, .. }
            | CamOperationKind::Circular { depth, .. }
            | CamOperationKind::Thread { depth, .. }
            | CamOperationKind::Slot { depth, .. }
            | CamOperationKind::Trace { depth, .. } => stock_top - depth,
            // 3D: down to the bodies' bottom, or as deep as asked.
            CamOperationKind::Surface3d { depth, .. } => depth.map_or(frame.model.0[2], |d| stock_top - d),
        }
    };
    // Where a height is measured from: a fixed level, or another of the operation's five
    // heights (0 clearance, 1 retract, 2 feed, 3 top, 4 bottom).
    enum From {
        At(f64),
        Of(usize),
    }
    let fixtures = |top: bool| -> f64 {
        let zs = frame.fixtures.iter().map(|(_, b)| if top { b.1[2] } else { b.0[2] });
        let z = if top { zs.fold(f64::NEG_INFINITY, f64::max) } else { zs.fold(f64::INFINITY, f64::min) };
        if z.is_finite() { z } else { frame.stock.0[2] }
    };
    let base = |which: usize, from: HeightFrom| -> Result<From> {
        Ok(From::At(match from {
            HeightFrom::StockTop => stock_top,
            HeightFrom::StockBottom => frame.stock.0[2],
            HeightFrom::ModelTop => frame.model.1[2],
            HeightFrom::ModelBottom => frame.model.0[2],
            HeightFrom::Origin => 0.0,
            HeightFrom::FixtureTop => fixtures(true),
            HeightFrom::FixtureBottom => fixtures(false),
            HeightFrom::ClearanceHeight => return Ok(From::Of(0)),
            HeightFrom::Retract => return Ok(From::Of(1)),
            HeightFrom::FeedHeight => return Ok(From::Of(2)),
            HeightFrom::TopHeight => return Ok(From::Of(3)),
            HeightFrom::BottomHeight => return Ok(From::Of(4)),
            // Feed only: the tool feeds in from the retract height.
            HeightFrom::Disabled if which == 2 => return Ok(From::Of(1)),
            HeightFrom::Disabled => return Err(bad(cmd, format!("{}: only the feed height can be disabled", op.name))),
            HeightFrom::HoleTop => match sketch {
                Some(id) => sketch_z(s, cmd, frame, id)?,
                None => stock_top,
            },
            HeightFrom::HoleBottom => by_depth_of(stock_top),
            HeightFrom::Sketch => match sketch {
                Some(id) => sketch_z(s, cmd, frame, id)?,
                None if matches!(op.kind, CamOperationKind::Face { .. }) => {
                    return Err(bad(cmd, format!("{}: a face cuts no sketch to measure a height from", op.name)));
                }
                None => contours_z(),
            },
        }))
    };
    let h = &op.heights;
    let given = [h.clearance, h.retract, h.feed, h.top, h.bottom];
    let mut z: [Option<f64>; 5] = [None; 5];
    // Each pass settles the heights whose reference is settled; five passes settle any chain,
    // and one still open after them refers round in a loop.
    for _ in 0..5 {
        for which in 0..5 {
            if z[which].is_some() {
                continue;
            }
            let (from, offset) = match given[which] {
                Some(g) => (base(which, g.from)?, if g.from == HeightFrom::Disabled { 0.0 } else { g.offset }),
                None => match which {
                    0 => (From::At(stock_top + setup.clearance), 0.0),
                    1 => (From::At(stock_top + setup.retract), 0.0),
                    2 => (From::Of(1), 0.0),
                    3 => (From::At(stock_top), 0.0),
                    _ => (From::At(f64::NAN), 0.0),
                },
            };
            z[which] = match from {
                From::At(v) if v.is_nan() => None,
                From::At(v) => Some(v + offset),
                From::Of(other) if other == which => {
                    return Err(bad(cmd, format!("{}: a height cannot be measured from itself", op.name)));
                }
                From::Of(other) => z[other].map(|v| v + offset),
            };
        }
        // The bottom left to the depth follows the top (a chamfer's goes below it).
        if z[4].is_none()
            && given[4].is_none()
            && let Some(top_z) = z[3]
        {
            z[4] = Some(by_depth_of(top_z));
        }
    }
    let [Some(clearance), Some(retract), Some(feed), Some(top), Some(bottom)] = z else {
        return Err(bad(cmd, format!("{}: the heights are measured from each other in a loop", op.name)));
    };
    // A chamfer's bottom is where its tip goes, whatever the bottom height says.
    let bottom = if matches!(op.kind, CamOperationKind::Chamfer { .. }) { by_depth_of(top) } else { bottom };
    if bottom >= top - 1e-9 {
        return Err(bad(cmd, format!("{}: the bottom height is not under the top height, so there is nothing to cut", op.name)));
    }
    if retract < top - 1e-9 {
        return Err(bad(cmd, format!("{}: the retract height is under the top height", op.name)));
    }
    if clearance < retract - 1e-9 {
        return Err(bad(cmd, format!("{}: the clearance height is under the retract height", op.name)));
    }
    if feed > retract + 1e-9 || feed < top - 1e-9 {
        return Err(bad(cmd, format!("{}: the feed height must be between the top and retract heights", op.name)));
    }
    Ok((cam::ops::Heights { clearance, retract }, top, bottom, feed))
}

/// A face's linking: Fusion's when its transition is set, else straight across, staying down
/// (older designs).
fn face_links(l: &solidcraft_doc::cam::CamLinking) -> cam::ops::FaceLinks {
    use solidcraft_doc::cam::CamTransition as T;
    let Some(t) = l.transition else { return cam::ops::FaceLinks::default() };
    let lead_in = l.vertical_radius.filter(|r| *r > 0.0);
    cam::ops::FaceLinks {
        retract: !l.keep_tool_down,
        stay_down_max: l.keep_tool_down.then(|| l.stay_down_distance.unwrap_or(50.8)),
        transition: match t {
            T::NoContact => cam::ops::Transition::NoContact,
            T::StraightLine => cam::ops::Transition::StraightLine,
            T::ShortestPath => cam::ops::Transition::ShortestPath,
            T::Smooth => cam::ops::Transition::Smooth,
        },
        lead_in,
        lead_out: match l.lead_out {
            CamLeadOut::Off => None,
            CamLeadOut::Same => lead_in,
            CamLeadOut::Own { radius, .. } => Some(radius).filter(|r| *r > 0.0),
        },
        extend_before_retract: l.extend_before_retract,
    }
}

/// How far below the top a chamfer's tip goes: its width over the tangent of the tool's half
/// angle, and its tip offset ([`cam::ops::chamfer_placement`]); a tool that is no V-bit, or a
/// chamfer the cone cannot reach, its width (the toolpath says what is wrong).
fn chamfer_depth(op: &CamOperation) -> f64 {
    let CamOperationKind::Chamfer { side, width, tip_offset, .. } = &op.kind else {
        return 0.0;
    };
    let c = cam::ops::ChamferOp {
        contours: Vec::new(),
        side: if *side == ContourSide::Inside { cam::ops::Side::Inside } else { cam::ops::Side::Outside },
        width: *width,
        tip_offset: *tip_offset,
        top: 0.0,
        heights: cam::ops::Heights { clearance: 0.0, retract: 0.0 },
        cutting: op.tool.cutting(),
        direction: cam::ops::Direction::Climb,
    };
    cam::ops::chamfer_placement(&c, &op.tool.as_cam()).map_or(*width, |(_, depth)| depth)
}

/// The plane of `sketch` in work Z.
fn sketch_z(s: &Session, cmd: &str, frame: &Frame, sketch: u64) -> Result<f64> {
    let st = s.world_state()?;
    let ss = st.sketches.iter().find(|x| x.feature == sketch).ok_or_else(|| bad(cmd, format!("no sketch {sketch} in the model")))?;
    check_plane(cmd, ss, frame.axes[2])?;
    let o = ss.plane.origin;
    Ok(frame.to_work([o.x, o.y, o.z])[2])
}

/// `path` with Fusion's feed height: where the tool is at the retract height `retract` (a rapid
/// down to it, or across at it after a retract between passes) and the next move feeds down,
/// it rapids on down to the feed height `feed` first, so it does not feed all the way from the
/// retract height. A rapid the tool lifts on stays.
fn down_to_feed(path: cam::Toolpath, retract: f64, feed: f64) -> cam::Toolpath {
    if feed >= retract - 1e-9 {
        return path;
    }
    let mut out: Vec<cam::Move> = Vec::with_capacity(path.moves.len() + 8);
    // Where each move went, so the links still name theirs.
    let mut moved: Vec<usize> = Vec::with_capacity(path.moves.len());
    let mut prev: Option<cam::toolpath::P3> = None;
    for (i, m) in path.moves.iter().enumerate() {
        let here = m.to();
        let at_retract = matches!(m, cam::Move::Rapid { .. }) && (here[2] - retract).abs() < 1e-6 && prev.is_none_or(|p| p[2] >= here[2] - 1e-9);
        let feeds_down = path.moves.get(i + 1).is_some_and(|n| !matches!(n, cam::Move::Rapid { .. }) && n.to()[2] < feed - 1e-9);
        let straight_down = prev.is_some_and(|p| (p[0] - here[0]).abs() < 1e-9 && (p[1] - here[1]).abs() < 1e-9 && p[2] > here[2]);
        if at_retract && feeds_down {
            moved.push(out.len());
            if straight_down {
                // Down past the retract height to the feed height in one rapid.
                out.push(cam::Move::Rapid { to: [here[0], here[1], feed] });
            } else {
                out.push(*m);
                out.push(cam::Move::Rapid { to: [here[0], here[1], feed] });
            }
        } else {
            moved.push(out.len());
            out.push(*m);
        }
        prev = out.last().map(cam::Move::to);
    }
    let links = path.links.iter().filter_map(|i| moved.get(*i).copied()).collect();
    cam::Toolpath { moves: out, links, ..path }
}

/// A contour's passes (Fusion's Passes tab): the roughing steps toward the wall, then the
/// finishing passes at it, each all the way down (a finishing step down: the last depth on its
/// own, after the others), and the last finishing pass again when asked.
fn contour_passes(base: &cam::ops::ContourOp, passes: &CamPasses, tool: &cam::Tool) -> std::result::Result<cam::Toolpath, cam::CamError> {
    let finish_feed = passes.finish_feed.unwrap_or(base.cutting.feed);
    let finishing = passes.finishing.unwrap_or(CamRadialPasses { count: 1, stepover: 0.0 });
    // (stock left on the wall, feed, a finishing pass), from the farthest pass to the wall.
    let mut walls: Vec<(f64, f64, bool)> = Vec::new();
    let finish_band = finishing.stepover * finishing.count.saturating_sub(1) as f64;
    if let Some(r) = passes.roughing {
        for k in (1..=r.count).rev() {
            walls.push((base.stock_to_leave + finish_band + r.stepover * k as f64, base.cutting.feed, false));
        }
    }
    for k in (0..finishing.count.max(1)).rev() {
        walls.push((base.stock_to_leave + finishing.stepover * k as f64, finish_feed, true));
    }
    if passes.repeat_finishing {
        walls.push((base.stock_to_leave, finish_feed, true));
    }
    let more = &passes.more;
    // A pass with the feeds untouched where nothing was asked, so a plain contour is cut as before.
    if walls.len() == 1 && passes.finishing_step_down.is_none() && passes.finish_feed.is_none() && !more.uneven_step_downs {
        return cam::ops::contour(base, tool);
    }
    // Finishing only at the final depth: the finishing passes cut one level, at the bottom, once
    // there are passes before them to take the rest.
    let final_only = more.finish_final_only && walls.iter().any(|w| !w.2);
    let mut out = cam::Toolpath::default();
    for (wall, feed, finish) in walls {
        let mut op = base.clone();
        op.stock_to_leave = wall;
        op.cutting.feed = feed;
        let bands = if final_only && finish {
            let d = base.depths;
            vec![cam::ops::Depths { top: d.bottom + d.step_down.min(d.top - d.bottom), bottom: d.bottom, step_down: d.step_down }]
        } else {
            depth_bands(base.depths, passes)
        };
        for (k, band) in bands.iter().enumerate() {
            let mut cut = op.clone();
            cut.depths = *band;
            // Holding tabs only on the depths they stand in.
            if k > 0 {
                cut.tabs = cut.tabs.filter(|t| t.height < band.top - base.depths.bottom);
            }
            out.moves.extend(cam::ops::contour(&cut, tool)?.moves);
        }
    }
    Ok(out)
}

/// The depths of a cut as bands cut one after another: the rough depths (whole step downs from
/// the top with the rest at the bottom, when the step downs are not even), then the finishing
/// step downs at the bottom, each `finishing_step_down` thick.
fn depth_bands(d: cam::ops::Depths, passes: &CamPasses) -> Vec<cam::ops::Depths> {
    let total = d.top - d.bottom;
    // Fusion's Finishing Stepdowns: 0 is none, whatever the finishing step down (a design from
    // before the count was kept has one).
    let count = f64::from(passes.more.finishing_step_downs.unwrap_or(1));
    let fin = passes.finishing_step_down.filter(|f| *f > 0.0 && count > 0.0);
    let finish = fin.map_or(0.0, |f| (f * count).min(total));
    let rough_bottom = d.bottom + finish;
    let mut out = Vec::new();
    if rough_bottom < d.top - 1e-9 {
        let rough = d.top - rough_bottom;
        if passes.more.uneven_step_downs && d.step_down < rough - 1e-9 {
            let whole = (rough / d.step_down - 1e-9).floor();
            let mid = d.top - whole * d.step_down;
            out.push(cam::ops::Depths { top: d.top, bottom: mid, step_down: d.step_down });
            if mid > rough_bottom + 1e-9 {
                out.push(cam::ops::Depths { top: mid, bottom: rough_bottom, step_down: mid - rough_bottom });
            }
        } else {
            out.push(cam::ops::Depths { top: d.top, bottom: rough_bottom, step_down: d.step_down });
        }
    }
    if let Some(f) = fin
        && finish > 1e-9
    {
        out.push(cam::ops::Depths { top: rough_bottom, bottom: d.bottom, step_down: f.min(finish) });
    }
    if out.is_empty() {
        out.push(d);
    }
    out
}

/// Fusion's Feed Optimization: the feed slowed for `distance` before and after a turn sharper
/// than `max_angle`, and on arcs tighter than `radius`. Inner corners only: turns away from the
/// material side (the material is on the right climbing, on the left conventional).
fn optimize_feed(path: &mut cam::Toolpath, f: &solidcraft_doc::cam::CamFeedOptimization, climb: bool) {
    let xy = |p: [f64; 3]| [p[0], p[1]];
    let mut out: Vec<cam::Move> = Vec::with_capacity(path.moves.len());
    let mut at = [0.0f64; 3];
    // Each move with its start, kept to look at the turns between neighbours.
    let mut moves: Vec<([f64; 3], cam::Move)> = Vec::with_capacity(path.moves.len());
    for m in &path.moves {
        moves.push((at, *m));
        at = m.to();
    }
    let flat = |from: [f64; 3], m: &cam::Move| match m {
        cam::Move::Line { to, .. } => (to[2] - from[2]).abs() < 1e-9 && cam::plane::length(to[0] - from[0], to[1] - from[1]) > 1e-9,
        cam::Move::Arc { to, .. } => (to[2] - from[2]).abs() < 1e-9,
        cam::Move::Rapid { .. } => false,
    };
    // The unit direction a move leaves `from` along, and arrives at its end along.
    let tangents = |from: [f64; 3], m: &cam::Move| -> Option<([f64; 2], [f64; 2])> {
        let unit = |v: [f64; 2]| {
            let l = cam::plane::length(v[0], v[1]);
            (l > 1e-12).then(|| [v[0] / l, v[1] / l])
        };
        match *m {
            cam::Move::Line { to, .. } => {
                let d = unit([to[0] - from[0], to[1] - from[1]])?;
                Some((d, d))
            }
            cam::Move::Arc { to, center, ccw, .. } => {
                let perp = |p: [f64; 2]| {
                    let r = [p[0] - center[0], p[1] - center[1]];
                    if ccw { [-r[1], r[0]] } else { [r[1], -r[0]] }
                };
                Some((unit(perp(xy(from)))?, unit(perp(xy(to)))?))
            }
            cam::Move::Rapid { .. } => None,
        }
    };
    // Whether the turn from move k into move k + 1 is sharp (and, inner only, away from the material).
    let sharp = |k: usize| -> bool {
        let (Some((fa, ma)), Some((fb, mb))) = (moves.get(k), moves.get(k + 1)) else { return false };
        if !flat(*fa, ma) || !flat(*fb, mb) {
            return false;
        }
        let (Some((_, a)), Some((b, _))) = (tangents(*fa, ma), tangents(*fb, mb)) else { return false };
        let angle = (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0).acos().to_degrees();
        let left = a[0] * b[1] - a[1] * b[0] > 0.0;
        angle > f.max_angle && (!f.inner_only || left == climb)
    };
    let slow = f.feed;
    for (k, &(from, m)) in moves.iter().enumerate() {
        let before = k > 0 && sharp(k - 1);
        let after = sharp(k);
        match m {
            cam::Move::Line { to, feed } if flat(from, &m) && (before || after) => {
                let len = cam::plane::length(to[0] - from[0], to[1] - from[1]);
                let point = |t: f64| std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t);
                let d = (f.distance / len).min(1.0);
                // Up to three pieces: slow, as it was, slow.
                let (a, b) = (if before { d } else { 0.0 }, if after { 1.0 - d } else { 1.0 });
                if a >= b {
                    out.push(cam::Move::Line { to, feed: feed.min(slow) });
                    continue;
                }
                if a > 0.0 {
                    out.push(cam::Move::Line { to: point(a), feed: feed.min(slow) });
                }
                out.push(cam::Move::Line { to: point(b), feed });
                if b < 1.0 {
                    out.push(cam::Move::Line { to, feed: feed.min(slow) });
                }
            }
            cam::Move::Arc { to, center, ccw, feed } if flat(from, &m) => {
                let r = cam::plane::length(from[0] - center[0], from[1] - center[1]);
                // A tight arc turning into the material is no inner corner.
                let tight = r < f.radius && (!f.inner_only || ccw == climb);
                let slowed = if tight || before || after { feed.min(slow) } else { feed };
                out.push(cam::Move::Arc { to, center, ccw, feed: slowed });
            }
            other => out.push(other),
        }
    }
    path.moves = out;
}

/// One operation's toolpath, or why it could not be made.
/// Post settings `over` (an object of some of their fields) put over `base`, checked: the
/// NC Program window's choices, for one run or kept in the setup.
fn post_over(cmd: &str, what: &str, base: &cam::PostSettings, over: &Value) -> Result<cam::PostSettings> {
    let Value::Object(over) = over else { return Err(bad(cmd, format!("`{what}` must be an object"))) };
    let mut merged = serde_json::to_value(base).map_err(|e| bad(cmd, e.to_string()))?;
    if let Value::Object(b) = &mut merged {
        for (k, v) in over {
            b.insert(k.clone(), v.clone());
        }
    }
    let parsed: cam::PostSettings = serde_json::from_value(merged).map_err(|e| bad(cmd, format!("`{what}`: {e}")))?;
    if !(parsed.arc_tolerance.is_finite() && parsed.arc_tolerance > 0.0 && parsed.arc_tolerance <= 10.0) {
        return Err(bad(cmd, format!("`{what}.arc_tolerance` must be more than 0 and at most 10 mm")));
    }
    if parsed.techno.park.iter().any(|v| !(v.is_finite() && v.abs() <= 100_000.0)) {
        return Err(bad(cmd, format!("`{what}.techno.park` must be numbers within 100 m")));
    }
    Ok(parsed)
}

/// An operation's toolpath in the setup's work coordinates: made in its own frame when it has a
/// tool orientation (`cam_multiaxis`), then brought back.
pub(crate) fn toolpath(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, op: &CamOperation) -> Result<cam::Toolpath> {
    // An operation with its own tool orientation is made in its own frame, then given back in
    // the setup's (`cam_orientation`).
    match super::cam_orientation::op_frame(s, cmd, setup, frame, op)? {
        Some((turned, own)) => {
            let path = toolpath_in(s, cmd, &turned, &own, op)?;
            Ok(super::cam_orientation::into_frame(&own, frame, path, op.passes.tolerance.unwrap_or(0.01)))
        }
        None => toolpath_in(s, cmd, setup, frame, op),
    }
}

/// An operation's toolpath in `frame`'s work coordinates.
pub(super) fn toolpath_in(s: &Session, cmd: &str, setup: &CamSetup, frame: &Frame, op: &CamOperation) -> Result<cam::Toolpath> {
    // Fabrication: laser, plasma and waterjet cuts (`cam_cutting`).
    if matches!(op.kind, CamOperationKind::ProfileCut { .. }) {
        return super::cam_cutting::toolpath(s, cmd, setup, frame, op);
    }
    let tool = op.tool.as_cam();
    let cutting = op.tool.cutting();
    let (heights, top, bottom, feed) = resolve_heights(s, cmd, setup, frame, op)?;
    let direction = match op.linking.direction {
        CutDirection::Climb => cam::ops::Direction::Climb,
        CutDirection::Conventional => cam::ops::Direction::Conventional,
    };
    let entry = match op.linking.entry {
        CamEntry::Plunge => cam::ops::Entry::Plunge,
        CamEntry::Ramp { angle } => cam::ops::Entry::Ramp { angle },
        CamEntry::Helix { radius, angle } => cam::ops::Entry::Helix { radius, angle },
    };
    let tolerance = op.passes.tolerance.unwrap_or(0.01);
    // Stock left on the floor raises the bottom of a contour, pocket or adaptive.
    let axial = match op.kind {
        CamOperationKind::Contour { .. } | CamOperationKind::Pocket { .. } | CamOperationKind::Adaptive { .. } | CamOperationKind::Face { .. } => {
            op.passes.more.axial_stock.unwrap_or(0.0)
        }
        _ => 0.0,
    };
    if axial > 0.0 && bottom + axial >= top - 1e-9 {
        return Err(bad(cmd, format!("{}: the axial stock to leave is the whole depth", op.name)));
    }
    let bottom = bottom + axial;
    let depths = || -> Result<cam::ops::Depths> {
        let total = top - bottom;
        // Multiple Depths off: the whole depth in one pass, as asked (Simulate flags a cut
        // deeper than the flutes); on: each step down at most the flutes' length.
        let pass = match op.step_down {
            Some(step) => step.min(tool.flute_length),
            None => total,
        };
        Ok(cam::ops::Depths { top, bottom, step_down: pass })
    };
    let fail = |e: cam::CamError| bad(cmd, format!("{}: {e}", op.name));
    let path = match &op.kind {
        // Made by `cam_cutting` (see the top of this function).
        CamOperationKind::ProfileCut { .. } => super::cam_cutting::toolpath(s, cmd, setup, frame, op),
        CamOperationKind::Face { stepover, stock_contours, .. } => {
            // Fusion's Stock Offset widens the area all round; its Pass Extension runs the rows
            // on further at their ends.
            let (min, max) = frame.stock;
            let grow = op.passes.more.stock_offset.unwrap_or(0.0);
            let run_on = grow + op.passes.more.pass_extension.unwrap_or(0.0);
            let (min, max) = ([min[0] - run_on, min[1] - grow], [max[0] + run_on, max[1] + grow]);
            // Only where the stock contours are, when any are picked.
            let regions = match stock_contours {
                Some(g) if g.sketch != 0 || !g.chains.is_empty() => regions(s, cmd, frame, g, tolerance)?,
                _ => Vec::new(),
            };
            let face = cam::ops::FaceOp {
                min: [min[0], min[1]],
                max: [max[0], max[1]],
                depths: depths()?,
                heights,
                stepover: *stepover,
                cutting,
                direction,
                adaptive: None,
                regions,
                links: face_links(&op.linking),
            };
            cam::ops::face(&face, &tool).map_err(fail)
        }
        CamOperationKind::Contour { geometry, side, tabs, .. } => {
            use super::cam_chains::Cut;
            // The sketch's outlines are cut on the operation's side; each chain picked on the
            // model on its own side.
            let mut cuts: Vec<(cam::Contour, Cut)> = sketch_regions(s, cmd, frame, geometry, tolerance)?
                .into_iter()
                .flat_map(|r| std::iter::once(r.outer).chain(r.islands))
                .map(|c| (c, Cut::Operation(false)))
                .collect();
            // An open chain's path: the tool's radius and the stock left to its left, climbing
            // (to its right conventional).
            let reach = tool.diameter / 2.0 + op.stock_to_leave;
            let reach = if op.passes.compensation == Compensation::Off { 0.0 } else { reach };
            let reach = if direction == cam::ops::Direction::Conventional { -reach } else { reach };
            // Where each closed chain's arrow is (cam.operation.chains draws it at the middle of
            // the chain's first piece, the way it is cut): the cut starts there when no
            // preferred lead-in position is picked.
            let climb = op.linking.direction == CutDirection::Climb;
            let mut arrows: Vec<[f64; 2]> = Vec::new();
            for chain in &geometry.chains {
                let loops = super::cam_chains::chain_loops(s, cmd, frame, chain, tolerance, super::cam_chains::OpenCut { offset: reach })?;
                for l in &loops {
                    let outside = match l.cut {
                        Cut::Open => None,
                        Cut::Outside => Some(true),
                        Cut::Inside => Some(false),
                        Cut::Operation(flip) => match side {
                            ContourSide::On => None,
                            ContourSide::Outside => Some(!flip),
                            ContourSide::Inside => Some(flip),
                        },
                    };
                    if let Some(outside) = outside
                        && l.contour.closed
                        && let Some(first) = l.contour.oriented(!(outside == climb)).segments().first()
                    {
                        arrows.push(midway(first).0);
                    }
                }
                cuts.extend(loops.into_iter().map(|l| (l.contour, l.cut)));
            }
            if cuts.is_empty() {
                return Err(bad(cmd, "pick a sketch's profiles or outlines on the model to cut"));
            }
            let op_side = match (op.passes.compensation, side) {
                (Compensation::Off, _) | (_, ContourSide::On) => cam::ops::Side::On,
                (_, ContourSide::Outside) => cam::ops::Side::Outside,
                (_, ContourSide::Inside) => cam::ops::Side::Inside,
            };
            let side_of = |cut: Cut| match (op.passes.compensation, cut) {
                (_, Cut::Open) | (Compensation::Off, _) => cam::ops::Side::On,
                (_, Cut::Outside) => cam::ops::Side::Outside,
                (_, Cut::Inside) => cam::ops::Side::Inside,
                (_, Cut::Operation(false)) => op_side,
                (_, Cut::Operation(true)) => match op_side {
                    cam::ops::Side::Outside => cam::ops::Side::Inside,
                    cam::ops::Side::Inside => cam::ops::Side::Outside,
                    on => on,
                },
            };
            // One pass of the contour cutter for each side, in the order the sides first come.
            let mut groups: Vec<(cam::ops::Side, Vec<cam::Contour>)> = Vec::new();
            for (c, cut) in cuts {
                let side = side_of(cut);
                match groups.iter_mut().find(|(s, _)| *s == side) {
                    Some((_, list)) => list.push(c),
                    None => groups.push((side, vec![c])),
                }
            }
            let l = &op.linking;
            let links = cam::ops::ContourLinks {
                lead_out: match l.lead_out {
                    CamLeadOut::Same => cam::ops::LeadOut::Same,
                    CamLeadOut::Off => cam::ops::LeadOut::Off,
                    CamLeadOut::Own { radius, length } => cam::ops::LeadOut::Own(cam::ops::Lead::new(radius, length)),
                },
                vertical_radius: l.vertical_radius,
                lead_in_feed: op.tool.extra.lead_in_feed,
                lead_out_feed: op.tool.extra.lead_out_feed,
                ramp_feed: op.tool.extra.ramp_feed,
                keep_down: l.keep_tool_down.then(|| l.lift_height.unwrap_or(0.0).max(l.safe_distance.unwrap_or(1.0))),
                stay_down_max: l.keep_tool_down.then(|| l.stay_down_distance.unwrap_or(50.8)),
            };
            let base = cam::ops::ContourOp {
                contours: Vec::new(),
                side: op_side,
                direction,
                depths: depths()?,
                heights,
                stock_to_leave: op.stock_to_leave,
                cutting,
                entry,
                tabs: tabs.map(|t| cam::ops::Tabs { layout: cam::ops::TabLayout::Count { count: t.count }, width: t.width, height: t.height }),
                lead: op.linking.lead.map(|l| cam::ops::Lead {
                    radius: l.radius,
                    length: l.length,
                    sweep: l.sweep.unwrap_or(90.0),
                    perpendicular: l.perpendicular,
                }),
                links,
                // Preferred lead-in positions, in work X and Y; none picked: where the arrows are.
                starts: if op.positions.lead_in.is_empty() {
                    arrows
                } else {
                    op.positions
                        .lead_in
                        .iter()
                        .map(|g| position_point(s, cmd, g).map(|p| frame.to_work(p)).map(|w| [w[0], w[1]]))
                        .collect::<Result<_>>()
                        .map_err(|e| bad(cmd, format!("{}: a preferred lead-in position: {e}", op.name)))?
                },
                both_ways: op.passes.more.both_ways,
                overlap: op.passes.more.finishing_overlap.unwrap_or(0.0),
            };
            let mut out = cam::Toolpath::default();
            for (side, contours) in groups {
                let path = contour_passes(&cam::ops::ContourOp { contours, side, ..base.clone() }, &op.passes, &tool).map_err(fail)?;
                out.moves.extend(path.moves);
            }
            Ok(out)
        }
        CamOperationKind::Pocket { geometry, stepover, .. } | CamOperationKind::Adaptive { geometry, stepover, .. } => {
            let adaptive = matches!(op.kind, CamOperationKind::Adaptive { .. });
            let mut out = cam::Toolpath::default();
            let bands = depth_bands(depths()?, &op.passes);
            for region in regions(s, cmd, frame, geometry, tolerance)? {
                for band in &bands {
                    let pocket = cam::ops::PocketOp {
                        region: region.clone(),
                        stepover: *stepover,
                        direction,
                        depths: *band,
                        heights,
                        stock_to_leave: op.stock_to_leave,
                        cutting,
                        entry,
                        adaptive: None,
                    };
                    let path = if adaptive {
                        cam::ops::adaptive_pocket(&pocket, &tool, &cam::ops::Adaptive::default())
                    } else {
                        cam::ops::pocket(&pocket, &tool)
                    }
                    .map_err(fail)?;
                    out.moves.extend(path.moves);
                    out.cycles.extend(path.cycles);
                }
            }
            Ok(out)
        }
        CamOperationKind::Drill { sketch, peck, cycle, hole_diameter, .. } => {
            let points = match hole_diameter {
                Some(d) => picked_holes(s, cmd, setup, frame, *d)?.iter().map(|h| h.center).collect(),
                None => circle_centres(s, cmd, frame, *sketch)?,
            };
            let drill = cam::ops::DrillOp {
                points,
                depths: depths()?,
                heights,
                peck: *peck || *cycle == CamHoleCycle::ChipBreak,
                chip_break: *cycle == CamHoleCycle::ChipBreak,
                canned_cycle: setup.post.canned_cycles,
                cutting,
                cycle: match *cycle {
                    CamHoleCycle::Drill | CamHoleCycle::ChipBreak => cam::ops::HoleCycle::Drill,
                    CamHoleCycle::Dwell { seconds } => cam::ops::HoleCycle::Dwell { seconds },
                    CamHoleCycle::Tap { pitch, left_hand } => cam::ops::HoleCycle::Tap { pitch, left_hand },
                    CamHoleCycle::Bore { dwell } => cam::ops::HoleCycle::Bore { dwell },
                },
                peck_reduction: 0.0,
                min_peck: 0.0,
            };
            cam::ops::drill(&drill, &tool).map_err(fail)
        }
        CamOperationKind::Bore { sketch, pitch, .. } => {
            let bore = cam::ops::BoreOp {
                holes: circles_of(s, cmd, frame, *sketch)?,
                depths: depths()?,
                pitch: pitch.unwrap_or(tool.diameter / 4.0),
                heights,
                stock_to_leave: op.stock_to_leave,
                direction,
                cutting,
            };
            cam::ops::bore(&bore, &tool).map_err(fail)
        }
        CamOperationKind::Circular { sketch, boss, stepover, .. } => {
            let circular = cam::ops::CircularOp {
                circles: circles_of(s, cmd, frame, *sketch)?,
                boss: *boss,
                stock_diameter: None,
                depths: depths()?,
                stepover: *stepover,
                heights,
                stock_to_leave: op.stock_to_leave,
                direction,
                cutting,
            };
            cam::ops::circular(&circular, &tool).map_err(fail)
        }
        CamOperationKind::Thread { sketch, pitch, external, left_hand, .. } => {
            let thread = cam::ops::ThreadOp {
                threads: circles_of(s, cmd, frame, *sketch)?,
                internal: !*external,
                pitch: *pitch,
                left_hand: *left_hand,
                depths: depths()?,
                heights,
                cutting,
            };
            cam::ops::thread_mill(&thread, &tool).map_err(fail)
        }
        CamOperationKind::Slot { geometry, .. } => {
            let slot = cam::ops::SlotOp {
                slots: outlines_of(s, cmd, frame, geometry, tolerance)?,
                depths: depths()?,
                heights,
                cutting,
                entry: match entry {
                    cam::ops::Entry::Plunge => cam::ops::Entry::Ramp { angle: 3.0 },
                    other => other,
                },
                stock_to_leave: op.stock_to_leave,
            };
            cam::ops::slot(&slot, &tool).map_err(fail)
        }
        CamOperationKind::Trace { geometry, side, .. } => {
            let trace = cam::ops::TraceOp {
                contours: outlines_of(s, cmd, frame, geometry, tolerance)?,
                side: match side {
                    TraceSide::Center => cam::ops::TraceSide::Center,
                    TraceSide::Left => cam::ops::TraceSide::Left,
                    TraceSide::Right => cam::ops::TraceSide::Right,
                },
                depths: depths()?,
                heights,
                cutting,
                entry,
                both_ways: op.passes.more.both_ways,
                lead: None,
                tabs: None,
            };
            cam::ops::trace(&trace, &tool).map_err(fail)
        }
        CamOperationKind::Chamfer { geometry, side, width, tip_offset } => {
            let chamfer = cam::ops::ChamferOp {
                contours: outlines_of(s, cmd, frame, geometry, tolerance)?,
                side: if *side == ContourSide::Inside { cam::ops::Side::Inside } else { cam::ops::Side::Outside },
                width: *width,
                tip_offset: *tip_offset,
                top,
                heights,
                cutting,
                direction,
            };
            cam::ops::chamfer(&chamfer, &tool).map_err(fail)
        }
        // 3D: over the bodies' mesh within the tolerance (`cam_surface`, `cam_3d`).
        CamOperationKind::Surface3d { .. } => {
            let ctx = super::cam_3d::Ctx { tool: tool.clone(), cutting, heights, top, bottom, direction, entry, tolerance };
            super::cam_3d::surface_toolpath(s, cmd, setup, frame, op, &ctx)
        }
    };
    // Rapids down end at the feed height: the tool comes down fast to it and feeds in from there
    // (a drill's cycle keeps its own retract plane).
    let path = if matches!(op.kind, CamOperationKind::Drill { .. }) { path } else { path.map(|p| down_to_feed(p, heights.retract, feed)) };
    // Retracts at the plunge feed when rapid retracts are not allowed, and the rapids the high
    // feedrate mode does not keep as rapids at the high feedrate.
    let path = path.map(|mut p| {
        link_rapids(&mut p, &op.linking, op.tool.plunge_feed);
        p
    });
    // The feed slowed at sharp inner corners, as asked.
    match (op.passes.more.feed_optimization, &op.kind) {
        (Some(f), CamOperationKind::Contour { .. } | CamOperationKind::Pocket { .. } | CamOperationKind::Adaptive { .. }) => path.map(|mut p| {
            optimize_feed(&mut p, &f, op.linking.direction == CutDirection::Climb);
            p
        }),
        _ => path,
    }
}

/// A rapid rate for times, where the machine doesn't say (mm/min); the high feedrate too.
const RAPID: f64 = 5000.0;

/// Fusion's High Feedrate Mode and Allow Rapid Retract on a toolpath: a rapid straight up is a
/// feed move at `plunge` when rapid retracts are not allowed; any other rapid the mode does not
/// keep goes at the high feedrate ([`RAPID`]).
fn link_rapids(path: &mut cam::Toolpath, l: &solidcraft_doc::cam::CamLinking, plunge: f64) {
    let mut at = [0.0f64; 3];
    for (k, m) in path.moves.iter_mut().enumerate() {
        let to = m.to();
        if let cam::Move::Rapid { .. } = m
            && k > 0
        {
            let moved: Vec<bool> = (0..3).map(|i| (to[i] - at[i]).abs() > 1e-9).collect();
            let axial = !moved[0] && !moved[1] && moved[2];
            let radial = !moved[2] && (moved[0] || moved[1]);
            let single = moved.iter().filter(|m| **m).count() <= 1;
            if axial && to[2] > at[2] && l.no_rapid_retract {
                *m = cam::Move::Line { to, feed: plunge };
            } else {
                let keep = match l.high_feed {
                    HighFeedMode::PreserveRapid => true,
                    HighFeedMode::PreserveAxialAndRadial => axial || radial,
                    HighFeedMode::PreserveAxial => axial,
                    HighFeedMode::PreserveRadial => radial,
                    HighFeedMode::PreserveSingleAxis => single,
                    HighFeedMode::AlwaysHighFeed => false,
                };
                if !keep {
                    *m = cam::Move::Line { to, feed: RAPID };
                }
            }
        }
        at = to;
    }
}

fn generate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.generate";
    let r: SetupRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let frame = frame(s, CMD, &setup)?;
    let mut ops = Vec::new();
    for op in setup.operations.iter().filter(|o| !o.suppressed) {
        // Made in the operation's own frame when it has a tool orientation: checked there (the
        // tool along its Z), drawn in the setup's.
        let entry = match super::cam_multiaxis::local_toolpath(s, CMD, &setup, &frame, op) {
            Ok((path, tilt)) => {
                let op_frame = tilt.as_ref().map_or(&frame, |(f, _)| f);
                // Arcs as points along them (within 0.01 mm), so corners and leads show round,
                // as they cut; a straight move is its end.
                let mut points: Vec<[f64; 3]> = Vec::with_capacity(path.moves.len());
                let mut rapid: Vec<bool> = Vec::with_capacity(path.moves.len());
                // Fusion's colours: the links (leads, transitions) apart from the cuts.
                let mut link: Vec<bool> = Vec::with_capacity(path.moves.len());
                let links: std::collections::BTreeSet<usize> = path.links.iter().copied().collect();
                let mut at = path.moves.first().map_or([0.0; 3], cam::Move::to);
                for (i, m) in path.moves.iter().enumerate() {
                    let along = match m {
                        cam::Move::Arc { .. } => cam::toolpath::move_points(at, m, 0.01),
                        _ => vec![m.to()],
                    };
                    rapid.extend(std::iter::repeat_n(matches!(m, cam::Move::Rapid { .. }), along.len()));
                    link.extend(std::iter::repeat_n(links.contains(&i), along.len()));
                    points.extend(along);
                    at = m.to();
                }
                let fixture =
                    fixture_hit(&setup, op_frame, op, &points).map(|name| format!("{} comes within the clearance of fixture {name}", op.name));
                let holder = holder_hit(s, &setup, op_frame, op, &points);
                let warning = [fixture, deeper_than_flutes(s, &setup, op_frame, op), holder].into_iter().flatten().collect::<Vec<_>>();
                let warning = (!warning.is_empty()).then(|| warning.join("; "));
                // The points in the setup's work coordinates, where the view draws them.
                if let Some((_, f3)) = &tilt {
                    for p in &mut points {
                        *p = f3.to_parent(*p);
                    }
                }
                json!({
                    "id": op.id, "name": op.name, "ok": true, "moves": path.moves.len(),
                    "cut_length": path.cut_length(), "time": path.duration(RAPID) * 60.0, "points": points, "rapid": rapid, "link": link,
                    "warning": warning,
                })
            }
            Err(e) => {
                json!({ "id": op.id, "name": op.name, "ok": false, "error": e.to_string(), "moves": 0, "cut_length": 0.0, "time": 0.0, "points": [], "rapid": [] })
            }
        };
        ops.push(entry);
    }
    let (min, max) = frame.world_stock_box();
    Ok(json!({
        "setup": id,
        "stock": { "min": min, "max": max, "outline": frame.stock_outline() },
        "origin": frame.origin,
        "axes": frame.axes,
        "operations": ops,
    }))
}

/// The first fixture the tool comes within the setup's clearances of: round its sides by the
/// radial clearance (and the tool's radius), and anywhere below its top plus the axial clearance
/// (the tool's shank is over its tip). Moves are the straight lines between the toolpath's
/// points (work mm), checked whole against each fixture's box.
/// With Multiple Depths off a milling operation cuts its whole depth in one pass, as asked: when
/// that is deeper than the tool's flutes are long, the warning that says so.
fn deeper_than_flutes(s: &Session, setup: &CamSetup, frame: &Frame, op: &CamOperation) -> Option<String> {
    if op.step_down.is_some() || matches!(op.kind, CamOperationKind::Drill { .. }) {
        return None;
    }
    let (_, top, bottom, _) = resolve_heights(s, "cam.generate", setup, frame, op).ok()?;
    let depth = top - bottom;
    (depth > op.tool.flute_length + 1e-9).then(|| {
        format!(
            "{}: one pass {depth:.3} mm deep is deeper than the tool's flutes are long ({:.3} mm); turn on Multiple Depths to cut it in steps",
            op.name, op.tool.flute_length
        )
    })
}

/// Whether the tool's holder runs into the stock or a fixture: cut deeper than the tool sticks
/// out of it (into stock as wide as the holder), or the holder's cylinder, `stick_out` above the
/// tip, through a fixture's box grown by the setup's clearances.
fn holder_hit(s: &Session, setup: &CamSetup, frame: &Frame, op: &CamOperation, points: &[[f64; 3]]) -> Option<String> {
    let holder = op.tool.extra.holder.as_ref()?;
    let reach = op.tool.stick_out();
    let (_, top, bottom, _) = resolve_heights(s, "cam.generate", setup, frame, op).ok()?;
    if top - bottom > reach + 1e-9 && holder.diameter > op.tool.diameter {
        return Some(format!(
            "{}: it cuts {:.3} mm deep but the tool sticks out of its holder only {reach:.3} mm: the holder would run into the stock",
            op.name,
            top - bottom
        ));
    }
    let grow = setup.fixture_radial + holder.diameter / 2.0;
    frame.fixtures.iter().find_map(|(name, (lo, hi))| {
        let lo = [lo[0] - grow, lo[1] - grow, lo[2] - holder.length];
        let hi = [hi[0] + grow, hi[1] + grow, hi[2] + setup.fixture_axial];
        let up = |p: [f64; 3]| [p[0], p[1], p[2] + reach];
        points
            .windows(2)
            .any(|w| segment_meets_box(up(w[0]), up(w[1]), lo, hi))
            .then(|| format!("{}: the tool's holder comes within the clearance of fixture {name}", op.name))
    })
}

fn fixture_hit<'a>(setup: &CamSetup, frame: &'a Frame, op: &CamOperation, points: &[[f64; 3]]) -> Option<&'a str> {
    let grow = setup.fixture_radial + op.tool.diameter / 2.0;
    frame.fixtures.iter().find_map(|(name, (lo, hi))| {
        let lo = [lo[0] - grow, lo[1] - grow, f64::NEG_INFINITY];
        let hi = [hi[0] + grow, hi[1] + grow, hi[2] + setup.fixture_axial];
        points.windows(2).any(|w| segment_meets_box(w[0], w[1], lo, hi)).then_some(name.as_str())
    })
}

/// Whether the segment `a`-`b` passes through the box `lo`..`hi` (slab test).
fn segment_meets_box(a: [f64; 3], b: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> bool {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for k in 0..3 {
        let d = b[k] - a[k];
        if d.abs() < 1e-12 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return false;
            }
            continue;
        }
        let (mut u, mut v) = ((lo[k] - a[k]) / d, (hi[k] - a[k]) / d);
        if u > v {
            std::mem::swap(&mut u, &mut v);
        }
        t0 = t0.max(u);
        t1 = t1.min(v);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// What Simulate plays: each operation's toolpath with the time each move ends at, its tool, and
/// the stock box in the work frame. The view cuts the stock itself as it plays (display only).
fn simulate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.simulate";
    let r: SimulateParams = crate::schema::read(CMD, p)?;
    // One operation: its own setup unless one is given.
    let of_op = r.operation.and_then(|op| s.doc.cam.setups.iter().find(|x| x.operations.iter().any(|o| o.id == op)).map(|x| x.id));
    if let Some(op) = r.operation
        && of_op.is_none()
    {
        return Err(bad(CMD, format!("no operation {op}")));
    }
    let id = setup_id(s, CMD, r.setup.or(of_op))?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    if let Some(op) = r.operation
        && !setup.operations.iter().any(|o| o.id == op)
    {
        return Err(bad(CMD, format!("operation {op} is not in setup {id}")));
    }
    let frame = frame(s, CMD, &setup)?;
    let mut clock = 0.0;
    let mut ops = Vec::new();
    for op in setup.operations.iter().filter(|o| !o.suppressed && r.operation.is_none_or(|only| o.id == only)) {
        let placed = super::cam_multiaxis::local_toolpath(s, CMD, &setup, &frame, op);
        // A tool orientation of its own: the moves in the setup's work coordinates, and the
        // operation's axes (world directions) for the tool drawn along its Z.
        let tilted_axes = placed.as_ref().ok().and_then(|(_, t)| t.as_ref()).map(|(f, _)| f.axes);
        match placed.map(|(path, tilt)| super::cam_multiaxis::in_setup(op, path, tilt.as_ref().map(|(_, f)| f))) {
            Ok(path) => {
                let mut times = Vec::with_capacity(path.moves.len());
                let mut at: Option<[f64; 3]> = None;
                for m in &path.moves {
                    if let Some(from) = at {
                        let rate = match *m {
                            cam::Move::Rapid { .. } => RAPID,
                            cam::Move::Line { feed, .. } | cam::Move::Arc { feed, .. } => feed,
                        };
                        if rate > 0.0 {
                            clock += cam::toolpath::move_length(from, m) / rate * 60.0;
                        }
                    }
                    times.push(clock);
                    at = Some(m.to());
                }
                ops.push(json!({
                    "id": op.id, "name": op.name, "ok": true, "tool": op.tool.as_cam(), "moves": path.moves, "times": times,
                    // The holder, `stick_out` above the tip, for Simulate's collisions.
                    "holder": op.tool.extra.holder.as_ref().map(|h| json!({ "diameter": h.diameter, "length": h.length, "stick_out": op.tool.stick_out() })),
                    // Fabrication: a cutter's kerf, drawn on the sheet in place of a cutter.
                    "kerf": op.tool.as_cutting().map(|t| t.kerf),
                    // 3+2 indexed: the operation's work axes in the world (its Z the tool's).
                    "axes": tilted_axes,
                }));
            }
            Err(e) => ops.push(json!({ "id": op.id, "name": op.name, "ok": false, "error": e.to_string() })),
        }
    }
    let (lo, hi) = frame.stock;
    Ok(json!({
        "setup": id,
        "origin": frame.origin,
        "axes": frame.axes,
        "stock": { "min": lo, "max": hi },
        "seconds": clock,
        "operations": ops,
    }))
}

fn machining_time(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.machining_time";
    let r: SetupRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let frame = frame(s, CMD, &setup)?;
    let mut total = 0.0;
    let mut ops = Vec::new();
    for op in setup.operations.iter().filter(|o| !o.suppressed) {
        let seconds = toolpath(s, CMD, &setup, &frame, op)?.duration(RAPID) * 60.0;
        total += seconds;
        ops.push(json!({ "id": op.id, "name": op.name, "seconds": seconds }));
    }
    Ok(json!({ "seconds": total, "operations": ops }))
}

/// Text for HTML: `&`, `<`, `>` and quotes written as entities.
fn html_text(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A length for the sheet: millimetres to three places, without trailing zeros.
fn sheet_mm(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

/// Fusion's Setup Sheet: one self-contained HTML page for the operator with the setup's stock,
/// work offset, post and program, its tools (once each, in the order first used) and its
/// operations with their tools, feeds, depths and times. Read-only; with `path` the page is also
/// written there.
fn setup_sheet(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.setup_sheet";
    let r: SetupSheetParams = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let frame = frame(s, CMD, &setup)?;
    let (min, max) = frame.stock;
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let mut tools: Vec<&CamTool> = Vec::new();
    let mut rows = String::new();
    let mut total = 0.0;
    let ops: Vec<&CamOperation> = setup.operations.iter().filter(|o| !o.suppressed).collect();
    for (k, op) in ops.iter().enumerate() {
        if !tools.iter().any(|t| t.number == op.tool.number) {
            tools.push(&op.tool);
        }
        let op_frame = super::cam_orientation::op_frame(s, CMD, &setup, &frame, op).ok().flatten().map(|(_, f)| f);
        let (depth, time) = match (toolpath(s, CMD, &setup, &frame, op), resolve_heights(s, CMD, &setup, op_frame.as_ref().unwrap_or(&frame), op)) {
            (Ok(path), Ok((_, top, bottom, _))) => {
                let seconds = path.duration(RAPID) * 60.0;
                total += seconds;
                (sheet_mm(top - bottom), format!("{}:{:02}", (seconds / 60.0).floor(), (seconds % 60.0).round().min(59.0)))
            }
            (Err(e), _) | (_, Err(e)) => (String::from("-"), html_text(&e.to_string())),
        };
        rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>T{} {}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            k + 1,
            html_text(&op.name),
            html_text(op.kind.kind()),
            op.tool.number,
            html_text(&op.tool.label()),
            sheet_mm(op.tool.spindle_rpm),
            sheet_mm(op.tool.feed),
            sheet_mm(op.tool.plunge_feed),
            depth,
            time,
        ));
    }
    let mut tool_rows = String::new();
    for t in &tools {
        tool_rows.push_str(&format!(
            "<tr><td>T{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            t.number,
            html_text(&t.label()),
            html_text(t.shape.label()),
            sheet_mm(t.diameter),
            sheet_mm(t.flute_length),
            t.flutes,
        ));
    }
    let post = cam::dialect(&setup.dialect).map_or_else(|| setup.dialect.clone(), |d| d.label().to_string());
    let minutes = format!("{}:{:02}", (total / 60.0).floor(), (total % 60.0).round().min(59.0));
    let html = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{name} setup sheet</title>\n<style>body{{font-family:sans-serif;margin:24px;color:#222}}\
         table{{border-collapse:collapse;margin:8px 0 20px}}td,th{{border:1px solid #bbb;padding:4px 8px;text-align:left}}th{{background:#eee}}\
         h1{{font-size:20px}}h2{{font-size:16px;margin-top:20px}}</style></head><body>\n<h1>{name}</h1>\n\
         <p>Program {program} &middot; {post} &middot; work offset G{offset} &middot; machining time {minutes}</p>\n\
         <h2>Stock</h2>\n<table><tr><th>Mode</th><th>X</th><th>Y</th><th>Z</th></tr>\
         <tr><td>{mode}</td><td>{x} mm</td><td>{y} mm</td><td>{z} mm</td></tr></table>\n\
         <h2>Tools</h2>\n<table><tr><th>Tool</th><th>Name</th><th>Type</th><th>Diameter (mm)</th><th>Flute length (mm)</th><th>Flutes</th></tr>\n{tool_rows}</table>\n\
         <h2>Operations</h2>\n<table><tr><th>#</th><th>Name</th><th>Type</th><th>Tool</th><th>Spindle (rpm)</th><th>Feed (mm/min)</th>\
         <th>Plunge (mm/min)</th><th>Depth (mm)</th><th>Time</th></tr>\n{rows}</table>\n</body></html>\n",
        name = html_text(&setup.name),
        program = html_text(&setup.program.number),
        post = html_text(&post),
        offset = 53 + u32::from(setup.program.work_offset.clamp(1, 6)),
        mode = html_text(setup.stock.mode.id()),
        x = sheet_mm(size[0]),
        y = sheet_mm(size[1]),
        z = sheet_mm(size[2]),
    );
    if let Some(path) = &r.path {
        std::fs::write(path, &html).map_err(|e| bad(CMD, format!("{path}: {e}")))?;
    }
    Ok(json!({ "html": html, "path": r.path, "tools": tools.len(), "operations": ops.len(), "seconds": total }))
}

// --- patterns, manual NC and sort by tool ----------------------------------------------------

/// The most patterns and manual NC blocks a setup has, and lines in one block.
const MAX_PATTERNS: usize = 100;
const MAX_MANUAL: usize = 200;
const MAX_MANUAL_LINES: usize = 2000;

/// The setup an item goes in: the one given, else the operation's, else the last.
fn item_setup(s: &Session, cmd: &str, setup: Option<u64>, operation: Option<u64>) -> Result<u64> {
    match (setup, operation.and_then(|id| find_operation(s, id))) {
        (None, Some((id, _))) => Ok(id),
        _ => setup_id(s, cmd, setup),
    }
}

fn item_name(cmd: &str, name: Option<&str>, base: &str, taken: usize) -> Result<String> {
    let name = name.map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| format!("{base}{}", taken + 1), str::to_string);
    if name.chars().count() > 120 {
        return Err(bad(cmd, "`name` is at most 120 characters"));
    }
    Ok(name)
}

fn pattern_new(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.pattern.new";
    let r: PatternParams = crate::schema::read(CMD, p)?;
    let id = item_setup(s, CMD, r.setup, r.operations.first().copied())?;
    let setup = s.doc.cam.setup(id).ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    if setup.patterns.len() >= MAX_PATTERNS {
        return Err(bad(CMD, format!("a setup has at most {MAX_PATTERNS} patterns")));
    }
    if r.operations.is_empty() {
        return Err(bad(CMD, "`operations` names the operations the pattern copies"));
    }
    let mut operations: Vec<u64> = Vec::new();
    for op in &r.operations {
        if !setup.operations.iter().any(|o| o.id == *op) {
            return Err(bad(CMD, format!("operation {op} is not in setup {}", setup.name)));
        }
        if let Some(other) = setup.patterns.iter().find(|x| x.operations.contains(op)) {
            return Err(bad(CMD, format!("operation {op} is in pattern {} already", other.name)));
        }
        if !operations.contains(op) {
            operations.push(*op);
        }
    }
    let count = r.count.unwrap_or(2);
    let kind = match r.kind.as_deref().unwrap_or("linear") {
        "linear" => cam::pattern::PatternKind::Linear { direction: r.direction.unwrap_or([1.0, 0.0]), count, spacing: r.spacing },
        "grid" => cam::pattern::PatternKind::Grid {
            direction: r.direction.unwrap_or([1.0, 0.0]),
            count,
            spacing: r.spacing,
            direction2: r.direction2.unwrap_or([0.0, 1.0]),
            count2: r.count2.unwrap_or(2),
            spacing2: r.spacing2.unwrap_or(r.spacing),
        },
        other => return Err(bad(CMD, format!("`kind` must be linear or grid, not {other}"))),
    };
    let order = match r.order.as_deref().unwrap_or("by_operation") {
        "by_operation" => cam::pattern::PatternOrder::ByOperation,
        "preserve_order" => cam::pattern::PatternOrder::PreserveOrder,
        "by_tool" => cam::pattern::PatternOrder::ByTool,
        other => return Err(bad(CMD, format!("`order` must be by_operation, preserve_order or by_tool, not {other}"))),
    };
    let pattern = cam::pattern::Pattern { kind, order, skipped: r.skipped.clone(), work_offsets: r.work_offsets };
    let copies = pattern.copies().map_err(|e| bad(CMD, e.to_string()))?.len();
    let name = item_name(CMD, r.name.as_deref(), "Pattern", setup.patterns.len())?;
    let setup = s.doc_mut().cam.setup_mut(id).ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    setup.patterns.push(CamPattern { name, operations, pattern });
    Ok(json!({ "setup": id, "pattern": setup.patterns.len() - 1, "copies": copies }))
}

fn pattern_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.pattern.delete";
    let r: SetupItemRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc_mut().cam.setup_mut(id).ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    if r.index >= setup.patterns.len() {
        return Err(bad(CMD, format!("setup {} has no pattern {}", setup.name, r.index)));
    }
    let gone = setup.patterns.remove(r.index);
    Ok(json!({ "setup": id, "deleted": gone.name }))
}

fn manual_nc(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.manual_nc";
    let r: ManualNcParams = crate::schema::read(CMD, p)?;
    let id = item_setup(s, CMD, r.setup, r.before)?;
    let setup = s.doc.cam.setup(id).ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    if setup.manual.len() >= MAX_MANUAL {
        return Err(bad(CMD, format!("a setup has at most {MAX_MANUAL} manual NC blocks")));
    }
    if let Some(op) = r.before
        && !setup.operations.iter().any(|o| o.id == op)
    {
        return Err(bad(CMD, format!("operation {op} is not in setup {}", setup.name)));
    }
    let lines: Vec<String> = r.code.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    if lines.is_empty() {
        return Err(bad(CMD, "`code` has no line to write"));
    }
    if lines.len() > MAX_MANUAL_LINES || lines.iter().any(|l| l.chars().count() > 256) {
        return Err(bad(CMD, format!("`code` is at most {MAX_MANUAL_LINES} lines of 256 characters")));
    }
    // What the setup's post would refuse, said now (the post says it again if the post changes).
    if let Some(dialect) = cam::dialect(&setup.dialect) {
        let Some(control) = dialect.manual_control() else {
            return Err(bad(CMD, format!("{} does not write manual G-code", dialect.label())));
        };
        for (k, line) in lines.iter().enumerate() {
            if let Some(why) = cam::manual::manual_refusal(line, control) {
                return Err(bad(CMD, format!("line {} has {why}", k + 1)));
            }
        }
    }
    let name = item_name(CMD, r.name.as_deref(), "Manual NC", setup.manual.len())?;
    let setup = s.doc_mut().cam.setup_mut(id).ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    setup.manual.push(CamManualNc { name, before: r.before, lines });
    Ok(json!({ "setup": id, "manual": setup.manual.len() - 1 }))
}

fn manual_nc_delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.manual_nc.delete";
    let r: SetupItemRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc_mut().cam.setup_mut(id).ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    if r.index >= setup.manual.len() {
        return Err(bad(CMD, format!("setup {} has no manual NC block {}", setup.name, r.index)));
    }
    let gone = setup.manual.remove(r.index);
    Ok(json!({ "setup": id, "deleted": gone.name }))
}

/// Items sorted by tool (each its cuts, tools and whether it stays put): the new order, and the
/// tool changes before and after.
fn by_tool_order(cuts: &[cam::sort::Cuts<'_>], tools: Vec<Vec<u32>>, fixed: &[bool]) -> (Vec<usize>, usize, usize) {
    let overlap = cam::sort::overlaps(cuts);
    let needs = cam::sort::dependencies(&tools, &overlap);
    let items: Vec<cam::sort::SortItem> = tools
        .into_iter()
        .zip(needs)
        .enumerate()
        .map(|(k, (tools, needs))| cam::sort::SortItem { tools, needs, fixed: fixed.get(k).copied().unwrap_or(false) })
        .collect();
    let sorted = cam::sort::by_tool(&items);
    let as_is: Vec<usize> = (0..items.len()).collect();
    let before = cam::sort::tool_changes(&items, &as_is);
    let after = cam::sort::tool_changes(&items, &sorted.order);
    (sorted.order, before, after)
}

/// Sort by tool: the setup's operations grouped by tool, so the program changes tools fewer
/// times, never one moved ahead of an earlier one cutting where it cuts or with its tool. A
/// pattern's operations move together; an operation with manual NC before it stays put.
fn sort_by_tool(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.sort_by_tool";
    let r: SetupRef = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    let frame = frame(s, CMD, &setup)?;
    let ops = &setup.operations;
    // The items: an operation, or a pattern's operations together.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut seen = vec![false; ops.len()];
    for (i, op) in ops.iter().enumerate() {
        if seen.get(i).copied().unwrap_or(true) {
            continue;
        }
        let group: Vec<usize> = match setup.patterns.iter().find(|x| x.operations.contains(&op.id)) {
            Some(pattern) => (0..ops.len()).filter(|&k| ops.get(k).is_some_and(|o| pattern.operations.contains(&o.id))).collect(),
            None => vec![i],
        };
        for &k in &group {
            if let Some(v) = seen.get_mut(k) {
                *v = true;
            }
        }
        groups.push(group);
    }
    // What each cuts: none when its toolpath fails (it then overlaps every other).
    let paths: Vec<Option<cam::Toolpath>> =
        ops.iter().map(|op| if op.suppressed { None } else { toolpath(s, CMD, &setup, &frame, op).ok() }).collect();
    let mut cuts: Vec<cam::sort::Cuts<'_>> = Vec::with_capacity(groups.len());
    let mut tools: Vec<Vec<u32>> = Vec::with_capacity(groups.len());
    let mut fixed: Vec<bool> = Vec::with_capacity(groups.len());
    for group in &groups {
        let mut cut = Some(Vec::new());
        let mut used: Vec<u32> = Vec::new();
        for &k in group {
            let (Some(op), Some(path)) = (ops.get(k), paths.get(k)) else { continue };
            if op.suppressed {
                continue;
            }
            if !used.contains(&op.tool.number) {
                used.push(op.tool.number);
            }
            match (path, cut.as_mut()) {
                (Some(path), Some(list)) => list.push((path, op.tool.diameter / 2.0)),
                _ => cut = None,
            }
        }
        cuts.push(cut);
        tools.push(used);
        fixed.push(group.iter().any(|&k| ops.get(k).is_some_and(|o| setup.manual.iter().any(|m| m.before == Some(o.id)))));
    }
    let (order, before, after) = by_tool_order(&cuts, tools, &fixed);
    let new: Vec<CamOperation> = order.iter().filter_map(|&g| groups.get(g)).flatten().filter_map(|&k| ops.get(k).cloned()).collect();
    let ids: Vec<u64> = new.iter().map(|o| o.id).collect();
    if new.len() == ops.len()
        && ids != ops.iter().map(|o| o.id).collect::<Vec<_>>()
        && let Some(setup) = s.doc_mut().cam.setup_mut(id)
    {
        setup.operations = new;
    }
    Ok(json!({ "setup": id, "order": ids, "tool_changes": after, "tool_changes_before": before }))
}

fn post(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "cam.post";
    let r: PostParams = crate::schema::read(CMD, p)?;
    let id = setup_id(s, CMD, r.setup)?;
    let setup = s.doc.cam.setup(id).cloned().ok_or_else(|| bad(CMD, format!("no setup {id}")))?;
    // Fabrication: a cutting setup has its own posts (`cam_cutting`).
    if setup.cutting.is_some() {
        return super::cam_cutting::post(s, CMD, &setup, &r);
    }
    let dialect_id = r.dialect.clone().unwrap_or_else(|| setup.dialect.clone());
    let dialect = cam::dialect(&dialect_id).ok_or_else(|| bad(CMD, format!("`dialect` must be one of {}", dialect_ids().join(", "))))?;
    let frame = frame(s, CMD, &setup)?;
    let mut operations = Vec::new();
    // Each operation's id beside it: patterns and manual NC find their places by it.
    let mut ids: Vec<u64> = Vec::new();
    let chosen = |id: u64| r.operations.as_ref().is_none_or(|list| list.contains(&id));
    for op in setup.operations.iter().filter(|o| !o.suppressed && chosen(o.id)) {
        // In the operation's own frame when it has a tool orientation: the post turns the
        // machine's rotary axes to it (`cam_multiaxis`).
        let (toolpath, tilt) = super::cam_multiaxis::local_toolpath(s, CMD, &setup, &frame, op)?;
        let orientation = tilt.map(|(_, f3)| cam::frame::WorkFrame { origin: f3.origin, z: f3.axes[2], x: f3.axes[0] });
        ids.push(op.id);
        operations.push(cam::ProgramOp {
            name: op.name.clone(),
            tool: op.tool.as_cam(),
            spindle_rpm: op.tool.spindle_rpm,
            // A left-hand tap turns counter-clockwise (G74).
            spindle: match op.kind {
                CamOperationKind::Drill { cycle: CamHoleCycle::Tap { left_hand: true, .. }, .. } => cam::SpindleDirection::Ccw,
                _ => cam::SpindleDirection::default(),
            },
            // The tool's coolant (M8 flood, M7 mist, or air where the controller has it).
            coolant: match op.tool.extra.coolant.as_str() {
                "flood" => cam::Coolant::Flood,
                "mist" => cam::Coolant::Mist,
                "air" => cam::Coolant::Air,
                _ => cam::Coolant::Off,
            },
            toolpath,
            copy: None,
            orientation,
        });
    }
    if operations.is_empty() {
        return Err(bad(CMD, "the setup has no operation to post"));
    }
    let number = r.program.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&setup.program.number).to_string();
    let comment = r.comment.clone().unwrap_or_else(|| setup.program.comment.clone());
    if number.chars().count() > 120 || comment.chars().count() > 400 {
        return Err(bad(CMD, "`program` is at most 120 characters and `comment` 400"));
    }
    let name = if comment.trim().is_empty() { number } else { format!("{number} {}", comment.trim()) };
    // This run's settings over the setup's.
    let settings = match &r.settings {
        Some(over) => post_over(CMD, "settings", &setup.post, over)?,
        None => setup.post.clone(),
    };
    let first = setup.program.work_offset.max(1);
    let count = setup.program.work_offsets.max(1);
    let safe_z = frame.stock_top() + setup.clearance;
    let mut list: Vec<(u64, cam::ProgramOp)> = ids.into_iter().zip(operations).collect();
    // Toolpath patterns: their operations again at each copy, where the first of them was.
    for pattern in &setup.patterns {
        let at: Vec<usize> = (0..list.len()).filter(|&i| list.get(i).is_some_and(|(id, _)| pattern.operations.contains(id))).collect();
        let Some(&start) = at.first() else { continue };
        if list.iter().any(|(id, op)| pattern.operations.contains(id) && op.orientation.is_some()) {
            return Err(bad(CMD, format!("{}: a pattern of an operation with its own tool orientation is not posted yet", pattern.name)));
        }
        if pattern.pattern.work_offsets && count > 1 {
            return Err(bad(CMD, format!("{}: a work offset per copy, and the setup in several work offsets: one or the other", pattern.name)));
        }
        let mut members: Vec<(u64, cam::ProgramOp)> = at.iter().filter_map(|&i| list.get(i).cloned()).collect();
        if pattern.pattern.order == cam::pattern::PatternOrder::ByTool {
            let cuts: Vec<cam::sort::Cuts<'_>> = members.iter().map(|(_, op)| Some(vec![(&op.toolpath, op.tool.diameter / 2.0)])).collect();
            let tools: Vec<Vec<u32>> = members.iter().map(|(_, op)| vec![op.tool.number]).collect();
            let (order, _, _) = by_tool_order(&cuts, tools, &[]);
            members = order.iter().filter_map(|&k| members.get(k).cloned()).collect();
        }
        let ops: Vec<cam::ProgramOp> = members.iter().map(|(_, op)| op.clone()).collect();
        let copies = cam::pattern::expand(&ops, &pattern.pattern, safe_z, first).map_err(|e| bad(CMD, format!("{}: {e}", pattern.name)))?;
        for &i in at.iter().rev() {
            list.remove(i);
        }
        let copies: Vec<(u64, cam::ProgramOp)> = copies.into_iter().filter_map(|c| members.get(c.member).map(|m| (m.0, c.op))).collect();
        list.splice(start..start, copies);
    }
    // Several work offsets: the operations again in each, by operation or by offset.
    let (list, op_offsets) = if count == 1 {
        (list, Vec::new())
    } else {
        let offsets = first..first.saturating_add(count);
        let pairs: Vec<(u8, &(u64, cam::ProgramOp))> = if setup.program.by_operation {
            list.iter().flat_map(|op| offsets.clone().map(move |n| (n, op))).collect()
        } else {
            offsets.flat_map(|n| list.iter().map(move |op| (n, op))).collect()
        };
        (pairs.iter().map(|(_, op)| (*op).clone()).collect(), pairs.iter().map(|(n, _)| *n).collect())
    };
    // Manual NC: before its operation's first cut (left out with it), or at the end.
    let manual: Vec<cam::manual::ManualBlock> = setup
        .manual
        .iter()
        .filter_map(|m| {
            let at = match m.before {
                Some(id) => list.iter().position(|(op, _)| *op == id)?,
                None => list.len(),
            };
            Some(cam::manual::ManualBlock { name: m.name.clone(), at, lines: m.lines.clone() })
        })
        .collect();
    let operations: Vec<cam::ProgramOp> = list.into_iter().map(|(_, op)| op).collect();
    let program = cam::Program { name, work_offset: first, safe_z, operations, op_offsets, manual };
    // The machine's rotary axes, for operations with a tool orientation of their own.
    let machine = super::cam_multiaxis::post_machine(&setup);
    let gcode = cam::post(&program, dialect.as_ref(), &settings, machine.as_ref()).map_err(|e| bad(CMD, e.to_string()))?;
    let mut reply = json!({ "gcode": gcode, "lines": gcode.lines().count(), "dialect": dialect_id });
    if let Some(path) = r.path {
        std::fs::write(&path, &gcode).map_err(|e| bad(CMD, format!("{path}: {e}")))?;
        reply["path"] = json!(path);
    }
    Ok(reply)
}

#[cfg(test)]
#[path = "cam_tests.rs"]
mod tests;
