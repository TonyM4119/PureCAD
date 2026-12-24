# Fusion 360 parity audit

Audit date: 2026-12-15, branch `fusion-parity-audit` made from `origin/cam-geometry` at
`185facedda`. Nothing in the code was changed.

**CAM.** The Manufacture workspace was taken out of PureCAD on 2026-12-23 and is kept on the
`cam-archive` branch; the CAM rows below describe that branch.

**Goal.** The owner's test is simple: a Fusion 360 user closes Fusion, opens PureCAD and carries
on working with very little to learn. This audit lists every place where that is not yet true.

**Sources.**
- Fusion's behaviour comes from its public documentation and general CAD knowledge. Every
  description is in this document's own words; no Autodesk text, icons, artwork or tooltips were
  copied.
- PureCAD's behaviour comes from reading the code: command ids in `crates/engine`, the ribbon in
  `crates/ui-egui/src/workspace.rs`, dialogs in `crates/ui-egui/src/dialogs*.rs`, keymaps and
  preferences. No GPL, LGPL or AGPL code was read.

**Classification used throughout.**
- **Matches**: works the way a Fusion user expects.
- **Differs**: exists, but its location, name, order, defaults or behaviour differ.
- **Missing**: not there.

Items marked *(verify)* rest on a detail of Fusion that should be checked against a current
Fusion install before anyone builds on it.

## Summary

PureCAD is already close to Fusion where people spend most of their time.

**What already matches:**
- **Design ribbon.** Solid, Surface, Mesh, Sheet Metal and Plastic tabs, in Fusion's order. Every
  tab ends with the Assemble, Construct, Inspect, Insert and Select groups, as Fusion's do.
- **Sketch tools.** The tools, the constraints and the one-letter keys all match.
- **Browser and timeline.** Both are at parity or better.
- **Joints.** Every joint type is there.
- **Inspect.** All of Fusion's analyses are there, plus extras.
- **Workspaces.** The switcher has Design, Manufacture, Drawing and Render.
- **Document tabs and Data Panel.** Fusion-style document tabs and a Data Panel laid out like
  Fusion's.
- **Manufacture setup dialog.** Its setup, stock, WCS and heights fields mirror Fusion's closely.

**The biggest gaps:**

1. **The right mouse button and the keys.**
   - In PureCAD's Fusion mouse preset, a right drag orbits the view, and the marking menu (the
     radial ring) is off by default. A Fusion user's first right-click opens a plain list instead.
   - Two common Fusion keys do something else in PureCAD:
     - Shift+S opens a quick menu, not Scripts and Add-Ins.
     - Ctrl+B is Print Face, not Compute All.
2. **Fusion's Modify menu is split up.**
   - Change Parameters, Physical Material, Appearance, Compute All and Delete are on the Manage
     tab, not in Solid › Modify.
3. **Manufacture is broad but not yet trustworthy for a production shop:**
   - Tools cannot be brought over from Fusion's tool library.
   - Tap, thread mill, face mill, slot and other tool types are missing.
   - NC Programs are not saved in the design.
   - There are no templates, machine library or stock material library.
   - The dialog offers "in control" and "wear" compensation, but the engine refuses both.
   - Eleven 3D strategies and all multi-axis operations are drawn faded (planned).
4. **`.f3d` import.**
   - The editable history is rebuilt only for designs that use Extrude, Revolve, Hole, Shell,
     Fillet, Chamfer, Pattern, Mirror and Move.
   - Any other feature turns the whole design into plain bodies.
   - Sketch splines are dropped. Joints and CAM setups are not imported.
5. **Drawing.**
   - The tools are spread over four tabs; Fusion has one toolbar.
   - Several annotation tools are still "coming soon".
   - There are no ASME templates and no DWG export.
6. **Missing whole areas.** These matter less day to day:
   - the Mesh tab's repair and editing tools
   - a Utilities tab with an in-app Scripts and Add-Ins runner
   - Animation, Simulation and Generative Design workspaces
   - cloud versions and collaboration

**Branches.** None of the in-progress branches named for this audit (`cam-geometry-tests`,
`sketch-ribbon`, `cam-milling-dialogs`, `cam-multiaxis`, `fusion-shortcuts`,
`fusion-design-dialogs`) was on `origin` at audit time. The rows they will cover are marked
*(in progress: branch)* below; re-check those rows once the branches merge.

## Ranked gaps

The table is ranked by impact on a switching Fusion user, then by effort, smallest first. Effort:
S is under a day, M is one to three nights, L is larger.

| Rank | Area | Fusion behaviour | PureCAD today | Gap type | Effort | Impact |
|---|---|---|---|---|---|---|
| 1 | Navigation: right button | A right-click opens the marking menu: a ring of eight common actions with an overflow list below. A right drag never orbits. | The Fusion preset orbits on a right drag (`right_drag_orbits = true`, `prefs/fields/navigation.rs:122`; `NAV_PRESETS`, `prefs.rs:312`). The radial ring exists (`context_menu.rs:750 radial_items`) but is off (`radial_context_menu = false`, `navigation.rs:120`). | Differs (default) | S | High |
| 2 | Keyboard | Shift+S opens Scripts and Add-Ins; Ctrl+B runs Compute All; one-letter keys for the common tools. | One-letter keys match. Shift+S opens the quick menu (`quick_menu.rs:24`) and Ctrl+B is Print Face. The default profile is `solidcraft` (`keyboard_profiles.rs:30`); `keyboard-profiles/fusion.json` changes only three keys. No default key for Fix, Mirror, Compute All or New Component. *(in progress: fusion-shortcuts)* | Differs | S | High |
| 3 | Solid › Modify menu | Modify ends with Delete, Physical Material, Appearance, Manage Materials, Change Parameters and Compute All. | These are registered at SOLID › MODIFY, but `SECTIONS` sends them to the Manage tab (MANAGE › PARAMETERS / MATERIALS / DESIGN, `workspace.rs` ~1162–1180), so Solid › Modify lacks them. | Differs (location) | S | High |
| 4 | CAM compensation | Compensation can be in computer, in control, wear, inverse wear or off; the post writes cutter compensation codes where needed. | The milling form offers all five, but `apply_passes` (`engine/src/cmd/cam.rs:2307`) refuses everything except `in_computer` and `off`, because the milling posts do not write G41/G42. Only Fabrication supports in-control compensation. | Differs (broken promise) | S | High |
| 5 | Model parameters | Every sketch and feature dimension becomes a named model parameter automatically (d1, d2 …), listed in Change Parameters and usable in expressions. | User parameters and expressions work (`parameters.*`). Driven dimensions start unnamed and are named later with `parameters.name_driven` (`cmd/parameters_tests.rs:1994`). *(verify how Change Parameters lists model dimensions)* | Differs | M | High |
| 6 | CAM tool library import | A Fusion tool library can be exported as a file and brought into other software. Shops keep hundreds of tools there. | Import and export use PureCAD's own JSON only (`cam.tool.import` / `cam.tool.export`, `dialogs_tool_library.rs`). There is no reader for Fusion's tool library export. | Missing | M | High |
| 7 | CAM tool types | Flat, ball, bull, chamfer, face mill, slot, dovetail, lollipop, radius, tapered, drill, centre drill, spot drill, counterbore, countersink, reamer, boring bar, tap, thread mill, probe, plus holders. | `CamToolShape` (`crates/doc/src/cam.rs:849`) has Flat, Ball, Bull nose, V-bit, Drill, Tapered, Laser, Plasma and Waterjet. Holders are one cylinder (`CamHolder`); `cam.solid_holder` and `cam.form_mill` are planned. | Missing | M | High |
| 8 | NC Programs | NC Programs are objects in the Manufacture browser: they keep their post, properties, output folder and operation list, and can be posted again later. | `cam.nc_program.new` opens the Post window (`cam_post_window.rs`); nothing is saved in the design or shown in the browser. | Differs | M | High |
| 9 | CAM templates and libraries | Template library (save and apply operation sets), machine library (kinematics, limits, post binding), stock material library. | `cam.templates`, `cam.machines` and `cam.stock_materials` are planned (`cmd/cam_ui.rs`). The setup's Machine field only picks a post dialect; stock material is a fixed list of 11 names. | Missing | M | High |
| 10 | Drawing annotations | One toolbar holds views, dimensions, text, leaders, symbols (surface texture, welding, GD&T), centre marks, hole and bend tables, parts lists and balloons. | Most work. Still faded "coming soon": leader note, chamfer note, surface texture, weld symbol, hatch, auto balloon, renumber, tidy and align (`drawing_workspace.rs` ~456–730; `cmd/drawing_ui.rs`). No hole table. | Missing (partly) | M | High |
| 11 | Drawing standard | ASME and ISO standards; inch sheet sizes (A–E) are common for US users. | `drawing.create` templates are `iso-a0`…`iso-a3` only. ASME is a `drawing.set` profile (`asme_y14_5`) with no ASME or ANSI-size templates, although new designs default to inches. | Missing | M | High |
| 12 | `.f3d` import coverage | Not a Fusion feature; this is what switching users depend on to bring old designs across. | `crates/f3d` plus `crates/io/src/f3d_design.rs` rebuild Extrude (and thin), Revolve, Hole, Shell, Fillet, Chamfer, rectangular and circular Pattern, Mirror, Move and Copy/Paste Bodies. Any other feature (Sweep, Loft, Combine, Split …) drops the whole history to bodies. Splines, ellipses and conics are left out of sketches. No joints or CAM setups. | Missing (partly) | L | High |
| 13 | CAM 3D strategies | Flat, Ramp, Morphed Spiral, Project, Blend, Morph, Corner, Flow, Deburr, Geodesic and 3+2 roughing. | All eleven are planned (`cmd/cam_ui.rs`). Ten 3D strategies work. | Missing | L | High |
| 14 | CAM multi-axis | Tool orientation on any operation; swarf, multi-axis contour, rotary and multi-axis finishing strategies. | Every multi-axis entry is planned; output is 3-axis only. *(in progress: cam-multiaxis, cam-milling-dialogs for Tool Orientation)* | Missing | L | High |
| 15 | View defaults | New designs open in a perspective view; the view cube has 26 clickable directions (faces, edges, corners). | Orthographic by default (`UiState.perspective: false`, `lib.rs:726`). The cube's edges are not clickable (`navigation_cube.rs:103-124`): 14 directions. Arrows turn the other way unless `invert_navigator_arrows` is set. | Differs | S | Med |
| 16 | CAM browser state | Each operation shows whether its toolpath is valid, outdated, failed or has warnings. Suppress / Enable from the right-click menu; folders; drag to reorder. | Failed operations show only a tooltip; outdated paths are drawn faded in the view. No state icons and no Suppress menu item, although the engine takes `suppressed` (`browser.rs` ~2281 `cam_setup_rows`, `manufacture_workspace.rs` 261–383). `cam.folder.new` is planned. | Differs | S | Med |
| 17 | CAM keys | Generate, Simulate, Post and Toolpath show/hide have keys. *(verify exact keys)* | None bound (`keymap.rs`, `keyboard_profiles.rs`). *(in progress: fusion-shortcuts)* | Missing | S | Med |
| 18 | Revolve | The extent type includes Full (a whole turn) besides Angle and To. | Angle or To Object only; Full is typed as 360°. | Missing | S | Med |
| 19 | Browser folders | Joint Origins and Rigid Groups have their own folders; Joints sits below the bodies. | Joints folder at the top; no Joint Origins or Rigid Groups folders (`browser.rs` ~2768). | Differs | S | Med |
| 20 | Nav bar: Grid and Snaps | Grid settings (fixed spacing), snap to grid, incremental move and set increments. | Grid on/off only; spacing adapts to zoom (`viewport.rs`, `engine::view::grid_step`). No incremental move snap. | Missing | M | Med |
| 21 | Pattern and Mirror | The object type can be Faces, Bodies, Features or Components; a Compute option (Optimized, Identical, Adjust) for feature patterns. | Bodies, Features and Components only; no Compute option (`dialogs.rs`, `cmd/features.rs`). | Missing | M | Med |
| 22 | Sweep | Type row (single path, path + guide rail, path + guide surface), a partial distance, taper and twist, and orientation choices named as Fusion names them. | Rails, twist, scale and orientation exist, but orientation uses PureCAD's names ("Turn with Path / Keep as Drawn / Follow Direction"). No Type row, no taper, no partial distance. | Differs | M | Med |
| 23 | Draft | Pull direction with flip, one side / two sides / symmetric, an angle handle in the view. | Faces, neutral plane and angle only; no flip, no two-sided options, no handle. | Missing (partly) | M | Med |
| 24 | Fillet | Rule Fillet (fillet every edge between faces or features by rule). | Constant, chord, variable, spline and two-distance fillets exist, with setback corners; there is no Rule Fillet. *(in progress: fusion-design-dialogs)* | Missing | M | Med |
| 25 | Direct modelling | A design can turn history capture off and become a direct-modelling design, then back on (adding a base feature). | No such mode; per-body `body.remove_history` only. | Missing | M | Med |
| 26 | Utilities tab | A Utilities tab with Make (3D print), Add-Ins (Scripts and Add-Ins, the app store) and utility tools. | No UTILITIES tab (its old commands map to MANAGE › DESIGN, `workspace.rs:1771`). Plugins are WebAssembly (`plugin.*`); scripts run through `purecad-cli run`. No in-app script runner. Send to Slicer is in INSERT. | Missing | M | Med |
| 27 | CAM setup sheet | An HTML setup sheet with a WCS picture, stock picture, tool and operation tables including heights, stock to leave and per-operation details. | One HTML file (`setup_sheet`, `cam.rs` ~4402): stock, tools and operations tables only; no images, no heights or stock to leave. | Differs | M | Med |
| 28 | CAM setup type | A single setup dialog chooses milling, turning or mill-turn, cutting or additive. | Three separate commands and forms: `cam.setup.new` (milling only), `cam.turning.setup.new` and `cam.cutting.setup`. | Differs | M | Med |
| 29 | Drawing ribbon | One drawing toolbar: Create, Modify, Geometry, Dimensions, Text, Symbols, Tables, Insert, Export. | Four tabs: Layout, Annotate, Parts & Tables, Review (`workspace.rs` `DRAWING_TABS`). | Differs | M | Med |
| 30 | Drawing export | PDF, DWG, DXF and CSV (parts list). | PDF, SVG, PNG and DXF (`drawing_workspace/export.rs`); no DWG. | Missing | M | Med |
| 31 | Mesh tab | Prepare and modify meshes: generate face groups, repair, erase and fill, remesh, reduce, smooth, plane cut, make closed, shell, combine and separate, reverse normal; tessellate a solid to a mesh; convert to solid. | Insert Mesh, Point Cloud, Reduce, Convert, Section Stack and Save As Mesh (`workspace.rs` MESH sections). The rest is missing. | Missing | L | Med |
| 32 | CAM stock simulation | Full 3D stock removal (undercuts included), machine simulation with collisions, gouge check against the model. | A 2.5D height map (`cam_simulate.rs`) with colour comparison and holder/shaft collisions against stock. `cam.simulate.machine` is planned. | Differs | L | Med |
| 33 | Cloud data | Designs live in cloud projects with automatic versions, version history, sharing and comments. | Local files only (`.pcad`); the Data Panel browses a local folder (`data_panel.rs`); lock files and GPG signing. No versions. | Missing (by design) | L | Med |
| 34 | Derive | Derive parts of another design into this one, kept up to date. | Insert Design links whole designs (`component.insert_design`); no selective derive. | Missing | L | Med |
| 35 | CAM other tabs | Additive, Inspection (probing), Utilities and Automation tabs. | Shown greyed (`MANUFACTURE_TABS_COMING`, `workspace.rs:68`); `cam.probe_wcs` is planned. | Missing | L | Med |
| 36 | Fabrication | Profile cutting with lead options, nesting and several strategies. | `cam.cutting.profile` only; no nesting in Manufacture (Design's `solid.arrange` exists). | Missing (partly) | L | Med |
| 37 | Dialog buttons | OK is to the left of Cancel. | Design dialogs read "Cancel OK"; only CAM forms use Fusion's order (`ok_first`, `ui-kit/src/actions.rs:342`). This is AGENTS.md's rule ("others keep PureCAD's"); the owner decides. | Differs (by rule) | S | Low |
| 38 | Up axis | Y up for new designs, unless the preference says Z up. *(verify the current Fusion default)* | Z up (`prefs/fields/design.rs:151`). | Differs | S | Low |
| 39 | Create menu | New Component is the first item of Create; Create Form is in Create. | New Component is in the Assemble group; forms are in Surface › FORMS. | Differs | S | Low |
| 40 | Measure | Precision and units in the dialog. | No precision or unit rows (`inspect.measure`). | Missing | S | Low |
| 41 | Scale | Scales sketches too. | Bodies only. | Missing | S | Low |
| 42 | Hole | Placement on an edge; taper-tapped threads. | Single (face plus up to two edge references) or Multiple (sketch points); no on-edge placement or taper tapped. *(in progress: fusion-design-dialogs)* | Missing | M | Low |
| 43 | Coil and Pipe | Coil has a Type row (revolutions and height, pitch, spiral) and a profile section; Pipe has a section shape and a partial length. | Coil has fixed rows and no spiral; Pipe is round only and full length. | Missing (partly) | M | Low |
| 44 | Selection | Paint selection; an edge-priority mode. | Window, crossing and lasso (`selection.rs:465`, `modules/selection_filter.rs`); no paint selection or edge priority. | Missing | M | Low |
| 45 | Silhouette Split | Splits a body along its silhouette as seen from a direction. | Not found. | Missing | M | Low |
| 46 | Export formats | SAT, SMT, F3D, FBX. | STEP, IGES, 3DM, STL, 3MF, OBJ, GLB, USD, URDF/SDF/MJCF (`crates/io/src/formats.rs`). | Missing (low use) | L | Low |
| 47 | Animation | An Animation workspace with storyboards, exploded-view steps and video export. | Exploded views in Design (`explode.create`) and motion studies; no storyboard workspace (plan in `docs/penumbra/ANIMATION_WORKSPACE.md`). | Missing | L | Low |
| 48 | Render | Turntable animation, local render gallery. | Progressive render with kept results and comparison (`render.result.*`); no turntable. | Missing (partly) | M | Low |
| 49 | Simulation / Generative | Stress, modal, thermal, shape optimisation and generative design (cloud). | None (note only). | Missing (note only) | L | Low |
| 50 | Stale docs | Not applicable. | `docs/ribbon-layout.md` describes SolidCraft's ribbon, not PureCAD's; `docs/drawing-workspace-ui.md` says nothing works; the top of `manufacture_workspace.rs` and `cmd/cam_ui.rs` say the CAM engine is still to come. | Differs (docs) | S | Low |

## Per-workspace detail

### Design: the ribbon as a whole

- **Tab row: Matches.**
  - The default Design row is Solid, Surface, Mesh, Sheet Metal, Plastic, Weldments, Annotate,
    Manage and View (`workspace.rs` `TABS` and `SPECIALTY_TABS`, `visible_tabs`).
  - Fusion's row is Solid, Surface, Mesh, Sheet Metal, Plastic and Utilities.
  - The order of the shared tabs matches. Weldments, Annotate, Manage and View are PureCAD
    additions; Utilities is missing (gap 26).
- **Shared groups: Matches.** Every Design tab ends with Assemble, Configure, Construct, Inspect,
  Insert and Select (`ASSEMBLE_GROUP`, `INSPECT_GROUP`, `INSERT_GROUP`).
  - Configure (parameters and configuration tables) has no Fusion equivalent in that position.
    Fusion has configurations, but they are reached differently. *(verify)*
- **Contextual tabs: Matches.** Sketch appears while editing a sketch, and Sheet Metal selects
  itself for sheet bodies. PureCAD's Assemble mode tab and Annotate mode are additions.

### Design: Solid tab

- **Create: Matches in content, differs in order.**
  - Contents: Extrude, Revolve, Hole, the three patterns, Cell Grid, Mirror, Rib, Web, Emboss and
    Thread, then the commands placed there by the registry: Sweep, Loft, Box, Cylinder, Sphere,
    Torus, Cone, Wedge, Dome, Coil, Pipe, Bounding Solid and Boundary Fill.
  - Fusion leads with New Component and has no Cone, Wedge, Dome or Cell Grid.
  - Not found:
    - Base Feature (part of direct modelling, gap 25)
    - Create Form (in Surface › FORMS instead, gap 39)
- **Modify: Differs.**
  - Contents: Press Pull, Fillet, Chamfer, Shell, Move/Copy, Align, Align Scan, Arrange, Convert to
    Sheet Metal and Tab and Slot, then Draft, Scale, Combine, Offset Face, Replace Face, Split Face,
    Split Body, Remove, Delete Face and Transform Face from the registry. Menu headings are Edges,
    Faces, Bodies and Specialise (`groups`).
  - Fusion's material, parameter and compute items are on Manage (gap 3).
  - Silhouette Split is missing (gap 45).
- **Construct: Matches.** All of Fusion's plane, axis and point methods are present, plus a few
  extras (`construct.*`).
- **Feature dialogs** (`dialogs.rs`, `cmd/features.rs`): all have live previews and accept
  expressions with units.
  - **Extrude: Differs (order).** Direction, extent and operation come before the Options group
    (thin, start, taper). Fusion puts Type, Start and Direction first. *(in progress:
    fusion-design-dialogs)*
  - **Revolve: Missing Full** (gap 18).
  - **Sweep: Differs** (gap 22).
  - **Loft: Differs (names).** Ends are labelled G0–G3, where Fusion uses Free, Direction, Tangent
    and Curvature.
  - **Fillet and Chamfer: Matches, except Rule Fillet** (gap 24).
  - **Hole: Matches,** except edge placement and taper tap (gap 42).
  - **Thread: Matches.**
  - **Shell: Matches.**
  - **Draft: Missing (partly)** (gap 23).
  - **Press Pull: Matches.** It routes to Fillet, Offset Face or Extrude by what is picked, as
    Fusion does (`lib.rs:4086`).
  - **Move/Copy: Matches.** All five move types, a copy option and a triad gizmo
    (`dialogs_move.rs`).
  - **Combine: Matches.**
  - **Split Body: Matches.**
  - **Patterns and Mirror: Missing Faces and Compute** (gap 21).
  - **Coil and Pipe:** gap 43.
  - **Scale:** gap 41.
  - **Canvas handles:** none for Draft, Combine, Split, Emboss, Rib, Pipe, Coil or the circular
    pattern.

### Design: Surface tab

- **Create: Matches.** Extrude, Revolve, Sweep, Loft and Thicken, then Boundary, Patch, Offset,
  Midsurface, Ruled, Blend and Offset Curve.
- **Edit: Differs (name).** Fusion calls this group Modify. It holds Trim, Untrim, Extend, Stitch
  and Split Body, then Unstitch, Reverse Normal, Fair, Surface Fillet and Chamfer, Match and Morph.
- **Forms: Differs (location).** T-spline forms (`form.*`) sit in a FORMS group here. In Fusion,
  Create Form is in Solid › Create and opens its own contextual environment.

### Design: Mesh tab

Mesh is its own tab, after Surface, as in Fusion. It holds Insert Mesh, Insert Point Cloud,
Reduce, Convert, Section Stack and Export (Save As Mesh). Fusion's prepare and modify tools are
missing (gap 31).

### Design: Sheet Metal tab

- **Matches** in content: Flange, Path Flange, Hem, Fold, Tab, Jog, Perforate, Press-in Hardware,
  Convert and Recognize, Unfold, Refold and Flat Pattern, DXF and bend-table export, and Rules.
- Fusion shows the flat pattern in its own contextual environment. Whether PureCAD's flat-pattern
  view behaves the same *(verify)* was not checked.

### Design: Plastic tab

**Matches.** Assign Rule and Manage Rules, then Extrude, Revolve, Rib, Web, Boss, Snap Fit, Lip,
Rest, Hole, Emboss, Thread, Pattern and Mirror, and the Modify tools.

### Design: Utilities tab

**Missing** (gap 26).

### Sketch

- **Matches** for tools (`sketch.*`, 158 commands):
  - lines, rectangles, circles, arcs, polygons, slots, splines, conic, ellipse, text and points
  - trim, extend, break, offset, fillet, chamfer, Move/Copy, scale
  - mirror and both patterns
  - every Fusion constraint, plus AutoConstrain
  - Project, Intersect, Include 3D and Project to Surface
  - DXF and SVG insert
- Keys L, R, C, D, T, O, P and X match.
- *(in progress: sketch-ribbon)* reorganises the Sketch tab's sections; this audit did not grade
  the menu order there.

### Assemble

- **Matches.**
  - Joint, with all seven motion types, snap points, offsets, angle, flip and animate.
  - As-built Joint, Joint Origin, Rigid Group, Drive Joints, Motion Link.
  - Contact sets, Ground, Capture and Revert Position.
  - New Component and Create Components from Bodies.
  - Activate, Edit in Place, linked designs (Insert Design, Update and Break Link).
- PureCAD adds assembly constraints, gear, rack and pinion, screw and cam joints, motion studies
  and an Assemble mode tab.
- **Differs:**
  - Exploded views live in Design (a scale slider), not in an Animation storyboard (gap 47).
  - Browser folders (gap 19).

### Inspect

- **Matches.** Measure, Interference, Curvature Comb, Zebra, Draft, Curvature Map, Isocurve,
  Accessibility, Minimum Radius, Section Analysis, Center of Mass and Component Colors, plus extras
  (Thickness, Compare, Clearance, Continuity, Socket Reach).
- **Differs:** Measure has no precision or unit rows (gap 40).

### Insert

- **Matches.** Insert Design, Insert Mesh, Insert STEP, SVG, DXF, Canvas, Decal, Point Cloud and
  the fastener and standard parts library.
- **Missing:** Derive (gap 34).
- **Not applicable:** Fusion's supplier catalogue inserts, because they depend on online services.

### Select

- **Matches.**
  - Window (left to right) and crossing (right to left) boxes, and lasso.
  - Selection priority modes and filters.
  - Ctrl and Shift to add or remove.
  - Double-click for chains and loops.
  - Click again (or hold) to pick what is underneath.
  - Named Selections, PureCAD's name for Fusion's Selection Sets (`select.*`, `named_selection.*`,
    `selection.rs`).
- **Missing:** paint selection (gap 44).

### Browser

- **Matches.**
  - The design row has an Activate radio and eye icons.
  - Folders: Document Settings (units), Named Views, Origin, Bodies, Sketches, Construction,
    Canvases and components.
  - Show All and Hide All, isolate, opacity, rename, drag into a component, and Find in Timeline.
- **Differs:**
  - Joints sits first (gap 19).
  - Opacity is a menu of percentages, not Fusion's opacity control.
  - The extra Point Clouds and Analysis folders are additions.

### Timeline

- **Matches or better** (`timeline.rs`, `ui-kit/src/history_bar.rs`):
  - feature icons, a marker you drag to roll back, drag to reorder
  - Edit Feature, Edit Profile Sketch, Suppress, Rename, Group, Find in Browser, Delete
  - error and warning colours, playback, Compute All
- PureCAD adds folding, a component scope, an optional side list and a 2D dependency timeline.
- **Missing:** turning history capture off (gap 25).

### Files and data

- **Differs by design.** Files are local `.pcad` designs. The Data Panel (`data_panel.rs`) shows
  `Documents/PureCAD` with subfolders as projects, laid out like Fusion's panel.
  - Present: autosave and recovery (every 5 minutes by default), document tabs, a Home page with
    recent designs, and a New chooser.
  - Missing: cloud versions, sharing and comments (gap 33).
- **Import.** STEP, IGES, 3DM, FreeCAD, KiCad, `.f3d`, STL, OBJ, 3MF, glTF, USD, point clouds,
  DXF, SVG and Gerber.
- **Export.** Gap 46.
- **`.f3d`.**
  - Opens from Open, from drag and drop, or with `file.insert_step` into a component.
  - It rebuilds history where it can, and keeps the design's units and user parameters.
  - It never writes `.f3d`.
  - Coverage is gap 12.
  - There is no user-facing `.f3d` page in `docs/book`.

### Navigation and the view

- **Mouse: Differs.**
  - The default preset is `fusion`: middle drag pans, Shift+middle orbits, the wheel zooms to the
    cursor.
  - But a right drag orbits and the ring is off (gap 1).
- **View cube: Differs.** It has faces, corners, rotate and roll arrows, Home, and a right-click
  menu with Orthographic/Perspective, Set Current as Home, and Set as Front/Top.
  - Edges are not clickable, and the default projection differs (gap 15).
  - PureCAD adds a Fit button and a gear beside the cube.
- **Navigation bar: Differs.**
  - Default order: Orbit, Pan, Zoom | Fit, Look At, Home | selection mode, visual style, display
    (`navigation_slots.rs:121`).
  - Fusion's order is Orbit, Look At, Pan, Zoom, Fit, then display, grid and snaps, and viewports.
  - Grid and Snaps is gap 20. Viewports are in the view-strip layout menu.
- **Keys: Differs** (gap 2).
  - F6 fits, as in Fusion.
  - Ctrl+1–7 give the standard views; Ctrl+8 is Look At.
  - Shift+R repeats the last command, where Fusion uses the marking menu or Enter. *(verify)*
- **S box: Matches.** S opens the command search with recent and pinned commands, and pins to the
  toolbar or shortcuts.
  - It opens under the ribbon, not at the cursor, unless `command_search_centred` is set.
- **Marking menu: Differs.** The ring (`radial_items`) holds Repeat, Delete, Press Pull, Hole,
  Create Sketch, Extrude, Undo and Move/Copy for Model. The Sketch ring is similar. There is no
  Manufacture ring. It is off by default (gap 1).

### Preferences

- **Matches.** Pages for General, Appearance, Layout, Graphics, Design, Sketch, Navigation, 3D
  mouse, Shortcuts and more; autosave interval; theme; language.
- **Differs:**
  - Default units are inches. This looks like the owner's choice, and Fusion follows the locale.
  - The up axis is Z (gap 38).
  - `apply_purecad_defaults` (`prefs.rs:76`) is the place to move saved preferences to new
    Fusion-like defaults.

### Manufacture

- **Workspace and tabs: Matches.** Milling, Turning, Additive, Inspection, Fabrication, Utilities
  and Automation in Fusion's order. Four of them are greyed (gap 35).
- **Setup: Matches closely** (`dialogs_manufacture.rs` `SetupForm`):
  - Setup, Stock and Post Process tabs.
  - WCS orientation and origin methods as Fusion's.
  - Nine stock modes, including from solid and from preceding setup.
  - Program number, comment and work offset.
  - Gaps 9 and 28. Probe WCS and manufacturing models are planned.
- **Operations: Matches in structure.**
  - Tool, Geometry, Heights, Passes and Linking tabs.
  - Heights have Fusion's five levels, each with a "from" reference and an offset.
  - Each field's menu offers expressions and per-user defaults.
- **Operations: Differs in depth.**
  - Passes and Linking fields vary by operation: leads and transitions only on Face and Contour,
    and no full retraction policy.
  - Compensation is gap 4.
  - Every operation carries the Untested notice, because `PROVEN` is empty
    (`dialogs_cam_items.rs:38`). That is correct by AGENTS.md until the owner proves them.
  - *(in progress: cam-milling-dialogs reworks these forms and adds Tool Orientation.)*
- **Working operations:**
  - 2D: Face, Adaptive, Contour, Pocket, Slot, Trace, Thread, Bore, Circular, Engrave, Chamfer.
  - Drilling: Drill, with cycles, and Hole Recognition.
  - 3D: Adaptive, Pocket, Steep and Shallow, Parallel, Contour, Horizontal, Spiral, Radial,
    Scallop, Pencil.
  - Turning: Face, Profile Roughing and Finishing, Groove, Thread, Bore, Chamfer, Part-off.
  - Fabrication: 2D Profile.
  - Setup items: Pattern, Manual NC.
  - Gaps 13, 14 and 36.
- **Modify group: Missing.** Trim, Delete Passes, Leads and Links, Replace Tool and Move Entry
  Positions are planned.
- **Tool library: Differs.** It has libraries, filters, a table, an editor and cutting-data presets
  (`dialogs_tool_library.rs`). Gaps 6 and 7. Lathe tools are a separate library.
- **NC and post: Differs.**
  - Posts are native Rust (`crates/cam/src/post/`), with no `.cps` code, as AGENTS.md requires.
  - Milling dialects: Grbl, grblHAL, RepRapFirmware, MillenniumOS, Mach3/4, LinuxCNC, Carvera,
    Techno, Fanuc, Haas, Centroid, Masso and UCCNC.
  - Turning and cutting have generic posts.
  - The NC Program window has Settings and Operations tabs.
  - Gap 8. Custom posts are not possible.
- **Simulation: Differs.** Stock removal, tool and holder display, a playback bar, comparison
  colours, collisions and statistics. Gap 32.
- **Setup sheet:** gap 27.
- **Browser and keys:** gaps 16 and 17.

### Drawing

- **Differs.**
  - New drawings start from a page of three cards (standard views, blank sheet, template), not one
    dialog with standard, units and sheet size together.
  - Working:
    - views: base, projected, section, detail, break, pictorial, flat pattern
    - dimensions: linear, radial, chain, baseline, ordinate, from the model
    - notes, centre marks and lines, GD&T, balloons, parts list, revision table
    - templates, update, print
    - PDF, SVG, PNG and DXF export
  - Auxiliary View works as a command, but its ribbon button is still faded.
  - Gaps 10, 11, 29 and 30.

### Render

- **Matches in substance.** Appearances, environments and HDR, studio presets, lights, a
  progressive in-canvas render on CPU or GPU, and kept results.
- **Differs in layout.** Look, Light, Frame and Output stages with an inspector, where Fusion has
  Setup, In-canvas Render and Render groups.
- Gap 48.

### Simulation and Generative Design (note only)

PureCAD has no finite-element analysis or generative design. Motion simulation, joint dynamics
and contact checks exist. Midsurface prepares shells for analysis elsewhere. Building these is
outside the near-term goal; listed as gap 49 only.

## Suggested next agent tasks

Each task is sized for about one night. Every task follows AGENTS.md:
- Branch from `origin/cam-geometry`, one branch per topic.
- New UI text goes in `assets/locales/pending/<slug>.json`.
- A design-format change gets one new file in `crates/doc/src/format/pending/`.
- Run `cargo xtask ci`, or say which checks ran.
- Never force-push.

Collision notes name the in-progress branches to stay clear of:
- `cam-geometry-tests`
- `sketch-ribbon`
- `cam-milling-dialogs` (every CAM milling operation form, plus Tool Orientation)
- `cam-multiaxis`
- `fusion-shortcuts`
- `fusion-design-dialogs` (Extrude, Fillet, Hole)

1. **Right button as Fusion's (gap 1).**
   - **Change:** in the `fusion` preset, a right click opens the radial ring and a right drag no
     longer orbits. Move saved preferences over by raising `PURECAD_DEFAULTS` to 3 in
     `apply_purecad_defaults`. Add a Manufacture ring (Generate, Simulate, Post, Edit, Delete,
     Repeat …).
   - **Files:**
     - `crates/ui-egui/src/prefs/fields/navigation.rs`
     - `crates/ui-egui/src/prefs.rs` (`NAV_PRESETS`, `apply_purecad_defaults`)
     - `crates/ui-egui/src/context_menu.rs` (`radial_items`)
     - tests in `context_menu.rs` (the radial-off assertion changes, with the reason)
   - **Collisions:**
     - Leave `keymap.rs` and `keyboard-profiles/` alone; they belong to `fusion-shortcuts`.
     - The PR states "Changes a default" (`solidcraft-preferences` skill).

2. **Fusion's Modify menu (gap 3) and New Component in Create (gap 39).**
   - **Change:** add `material.assign`, `appearance.assign`, `parameters.change`,
     `timeline.compute_all` and `timeline.delete` to the end of the MODEL and PLASTIC MODIFY menus,
     and `component.create` to the head of Create. Keep their Manage homes so saved layouts still
     resolve (`destination`).
   - **Files:**
     - `crates/ui-egui/src/workspace.rs`: only the `MODEL`/`PLASTIC` `CREATE`/`MODIFY` `Section`
       blocks and `groups()`
     - a test in the existing workspace test file
   - **Collisions:**
     - `sketch-ribbon` edits the SKETCH `Section` blocks of the same file. Touch no other block,
       and rebase onto it if it lands first.

3. **Import Fusion tool libraries (gap 6).**
   - **Change:** read a tool library file exported from Fusion (reading Fusion formats is allowed
     for interoperability; learn the format from the owner's own exports). Map the shapes PureCAD
     knows, report the rest by name, and keep cutting-data presets.
   - **Files:**
     - a new `crates/cam/src/tool_import.rs` (or under `crates/engine/src/cmd/cam.rs`, extending
       `cam.tool.import` with a `format` parameter)
     - an Import choice in `crates/ui-egui/src/dialogs_tool_library.rs`
     - hand-made fixtures only; no exported Fusion files are committed
   - **Collisions:**
     - Stay out of `dialogs_manufacture.rs`; that is `cam-milling-dialogs`.
     - Run before task 4 or after it, not alongside: both touch the tool library dialog.

4. **More tool types (gap 7).**
   - **Change:** add Face Mill, Slot Mill, Dovetail, Radius Mill, Counterbore, Countersink,
     Reamer, Tap and Thread Mill to `CamToolShape`, with their cutter fields, simulation
     silhouettes and library editor rows.
   - **Files:**
     - `crates/doc/src/cam.rs`
     - one new `crates/doc/src/format/pending/cam-tool-shapes.rs`
     - `crates/cam/src/` (the tool profile used by simulation)
     - `crates/ui-egui/src/dialogs_tool_library.rs`
   - **Collisions:**
     - Do not change existing toolpath test expectations (`cam-geometry-tests`).
     - The operation forms' tool filtering belongs to `cam-milling-dialogs`; leave a note in the PR
       instead.

5. **NC Programs saved in the design (gap 8).**
   - **Change:** a `CamNcProgram` record (post, properties, output folder, file name, operations)
     shown under the setups in the browser. Edit, Post and Delete from its menu. The Post window
     opens on it.
   - **Files:**
     - `crates/doc/src/cam.rs`, one pending format file
     - `crates/engine/src/cmd/cam.rs` (`cam.nc_program.*` commands)
     - `crates/ui-egui/src/cam_post_window.rs`
     - `crates/ui-egui/src/browser.rs` (`cam_setup_rows`)
     - `crates/ui-egui/src/manufacture_workspace.rs` (menus)
   - **Collisions:** stay out of `dialogs_manufacture.rs` (`cam-milling-dialogs`) and the keymap
     (`fusion-shortcuts`).

6. **Compensation the posts can honour (gap 4).**
   - **Change:** make the milling posts write cutter compensation for "in control", "wear" and
     "inverse wear", with lead-in and lead-out moves that meet the controller's rules. Then
     `apply_passes` can accept these modes. Start with the Fanuc, Haas and LinuxCNC dialects; the
     others keep refusing, with a clear message naming the post.
   - **Files:**
     - `crates/cam/src/post/` (dialects and their tests)
     - `crates/engine/src/cmd/cam.rs` (`apply_passes`)
   - **Collisions:**
     - The form's choice list is in `dialogs_manufacture.rs`, owned by `cam-milling-dialogs`; tell
       that branch which modes now work, and do not edit the form.
     - Add new post tests, rather than changing `cam-geometry-tests`' expectations.

7. **Manufacture browser state (gap 16).**
   - **Change:** per-operation status icons (valid, outdated, failed, warning). Suppress and Enable
     in the operation menu. Make `cam.folder.new` work, with drag to reorder within a setup.
   - **Files:**
     - `crates/ui-egui/src/browser.rs` (`cam_setup_rows`)
     - `crates/ui-egui/src/manufacture_workspace.rs`
     - `crates/engine/src/cmd/cam.rs` and `cam_ui.rs` (remove the planned `cam.folder.new` entry)
     - one pending format file for folders
   - **Collisions:** no keys (`fusion-shortcuts`); no form edits (`cam-milling-dialogs`).

8. **`.f3d` history: Sweep, Loft, Combine and sketch splines (gap 12).**
   - **Change:** map these features and fit-point and control-point splines in
     `crates/io/src/f3d_design.rs`, `crates/io/src/f3d_sketches.rs` and `crates/f3d/src/`. Keep
     the rule that a rebuild is kept only when every body matches. Add a short user page under
     `docs/book/src/guide/` that says what is rebuilt.
   - **Files:** as named above, plus hand-made fixtures. Never commit Fusion-made files.
   - **Collisions:** none of the listed branches touches the importer.

9. **Revolve Full, and Draft flip and two-sided (gaps 18, 23).**
   - **Change:** add a Full extent type to Revolve. Add a flip pull direction, one-side, two-sides
     and symmetric options to Draft, and an angle handle in the view.
   - **Files:**
     - `crates/engine/src/cmd/features.rs` (Revolve and Draft parameters)
     - `crates/ui-egui/src/dialogs.rs`: only the Revolve and Draft arms
     - `crates/ui-egui/src/canvas.rs` (handle)
     - a pending format file if Draft stores new fields
   - **Collisions:**
     - `fusion-design-dialogs` edits the Extrude, Fillet and Hole arms of `dialogs.rs`; keep each
       edit inside the Revolve and Draft arms, and rebase if it lands first.

10. **View defaults as Fusion's (gaps 15, 20).**
    - **Change:** a perspective view by default for new sessions. Clickable cube edges, giving 26
      directions. Arrow direction as Fusion's. A Grid and Snaps menu on the navigation bar
      (spacing, snap to grid, incremental move and its steps).
    - **Files:**
      - `crates/ui-egui/src/lib.rs` (`UiState`)
      - `crates/ui-egui/src/navigation_cube.rs`
      - `crates/ui-egui/src/prefs/fields/navigation.rs`
      - `crates/ui-egui/src/navigation_slots.rs`
      - `crates/ui-kit/src/nav_bar.rs`
    - **Collisions:**
      - It shares `prefs/fields/navigation.rs` and `apply_purecad_defaults` with task 1; run after
        task 1, or fold both into one branch.
      - It changes defaults, so the PR states "Changes a default".
