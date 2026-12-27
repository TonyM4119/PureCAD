//! Feature-specific field declarations. Draft bindings are disjoint, including across mode changes.
use super::{Dialog, Kind, offset_through_point};
use crate::tool_form::Field;
use solidcraft_ui_intent::form::Quantity;

pub(super) fn fields(d: &mut Dialog) -> Option<Vec<Field<'_>>> {
    if matches!(d.kind, Kind::Arrange { .. }) {
        return Some(arrange_fields(d));
    }
    let through_point = offset_through_point(d).is_some();
    Some(match &mut d.kind {
        Kind::Dome { height, spherical, reverse } => vec![
            Field::positive("height", "Height", height, "").with_quantity(Quantity::Length),
            Field::binary("shape", "Shape", spherical, ["ui.dome_elliptical", "ui.dome_spherical"]),
            Field::options("feature_options", vec![Field::toggle("reverse", "ui.dome_reverse", reverse)]),
        ],
        Kind::VertexChamfer { distance, distance2, distance3 } => vec![
            Field::expr("distance", "Distance", distance, "").with_quantity(Quantity::Length),
            Field::expr("distance2", "Distance 2", distance2, "").with_quantity(Quantity::Length),
            Field::expr("distance3", "Distance 3", distance3, "").with_quantity(Quantity::Length),
        ],
        Kind::Pipe { diameter, wall, hollow, operation } => {
            let tube = *hollow == 1;
            vec![
                Field::expr("diameter", "Diameter", diameter, "").with_quantity(Quantity::Length),
                Field::choice("pipe_type", "Type", hollow, &super::PIPE_TYPES),
                Field::expr("wall", "Wall", wall, "").with_quantity(Quantity::Length).enabled(tube),
                Field::choice("pp_op", "Operation", operation, &crate::dialogs_new_component::LABELS).reveals(&[super::targets::TARGETS]),
            ]
        }
        Kind::Scale { factor, per_axis, factor_x, factor_y, factor_z } => {
            let separate = *per_axis;
            let mut fields = vec![Field::binary("scale_type", "Type", per_axis, ["scale.uniform", "scale.per_axis"])];
            if separate {
                fields.extend([
                    Field::positive("x", "X", factor_x, "").with_quantity(Quantity::Unitless),
                    Field::positive("y", "Y", factor_y, "").with_quantity(Quantity::Unitless),
                    Field::positive("z", "Z", factor_z, "").with_quantity(Quantity::Unitless),
                ]);
            } else {
                fields.push(Field::positive("uniform", "Scale factor", factor, "").with_quantity(Quantity::Unitless));
            }
            fields
        }
        Kind::Rib { new_body, thickness, depth, fillet, draft, pull, flip, normal, extend, symmetric, .. } => {
            let mut options = vec![Field::toggle("flip", "Flip", flip), Field::toggle("symmetric", "ui.symmetric", symmetric)];
            if !*normal {
                options.push(Field::toggle("extend", "ui.rib_extend_ends", extend));
            }
            let has_draft = !draft.trim().is_empty();
            let joined = !*new_body;
            vec![
                Field::binary("direction", "Direction", normal, ["In plane", "Normal"]),
                Field::positive("thickness", "Thickness", thickness, ""),
                Field::positive("depth", "Depth", depth, solidcraft_ui_text::tr_label("to the next face")),
                Field::binary("operation", "Operation", new_body, ["ui.join", "ui.new_body"]),
                Field::expr("fillet", "ui.rib_root_fillet", fillet, solidcraft_ui_text::tr_label("none"))
                    .with_quantity(Quantity::Length)
                    .enabled(joined),
                Field::expr("draft", "ui.rib.draft_angle", draft, solidcraft_ui_text::tr_label("none")).with_quantity(Quantity::Angle),
                Field::text("pull", "ui.pull_direction", pull, tr!("ui.rib.auto_pull")).enabled(has_draft),
                Field::section("feature_options", "Options", true, options),
            ]
        }
        Kind::Emboss { depth, deboss, offset_x, offset_y, angle } => vec![
            Field::expr("depth", "Depth", depth, ""),
            Field::binary("type", "Type", deboss, ["Emboss", "Deboss"]),
            Field::expr("offset_x", "Offset X", offset_x, solidcraft_ui_text::tr_label("none")),
            Field::expr("offset_y", "Offset Y", offset_y, solidcraft_ui_text::tr_label("none")),
            Field::expr("angle", "Angle", angle, solidcraft_ui_text::tr_label("none")),
            Field::hint("wrap_note", tr!("ui.emboss_wrap_note")),
        ],
        Kind::Draft { angle, tangent } => {
            // A tangent draft measures the angle from the pull direction, not from the wall.
            let field = Field::expr("angle", "Angle", angle, "");
            let field = if *tangent { field } else { field.with_help(tr!("ui.draft.angle_tip")) };
            vec![field, Field::toggle("tangent", "ui.continuity_tangent", tangent).with_help(tr!("ui.draft_tangent_tip"))]
        }
        Kind::OffsetPlane { offset } if !through_point => vec![Field::expr("offset", "Distance", offset, "")],
        Kind::TangentPlane { angle } if d.inputs.get(1).is_some_and(|i| !i.items.is_empty()) => vec![Field::expr("angle", "Angle", angle, "")],
        Kind::PathPlane { t, chain, lie_along, .. } => vec![
            Field::expr("position", "Position (0 to 1)", t, ""),
            Field::binary("orientation", "ui.orientation", lie_along, ["ui.path_plane_across", "ui.path_plane_along"]),
            Field::toggle("chain", "Tangent chain", chain),
        ],
        Kind::Construct { t: Some(t), chain, .. } => {
            let mut fields = vec![Field::expr("position", "Position (0 to 1)", t, "")];
            if let Some(chain) = chain {
                fields.push(Field::toggle("chain", "Tangent chain", chain));
            }
            fields
        }
        Kind::MeshConvert { tolerance, method, repair, replace_source } => vec![
            Field::choice("mesh_convert_method", tr!("ui.mesh_convert.method"), method, &super::MESH_CONVERT_METHOD_LABELS)
                .with_help(tr!("ui.mesh_convert.method_tip")),
            Field::expr("tolerance", "Tolerance", tolerance, ""),
            Field::section(
                "mesh_convert_options",
                "Options",
                true,
                vec![Field::toggle("repair", "Repair mesh first", repair), Field::toggle("replace_source", "Replace source mesh", replace_source)],
            ),
        ],
        Kind::MeshReduce { mode, count, percentage, replace_source } => {
            let target = if *mode == 0 {
                Field::expr("percentage", "Retained percentage", percentage, "")
            } else {
                Field::expr("count", "Triangle count", count, "")
            };
            vec![
                Field::segments("target", "Target", mode, &["Retained percentage", "Triangle count"], &[]),
                target,
                Field::section("mesh_reduce_options", "Options", true, vec![Field::toggle("replace_source", "Replace source mesh", replace_source)]),
            ]
        }
        Kind::MeshSectionStack { from, to, spacing, extrude } => vec![
            Field::expr("spacing", "Spacing", spacing, ""),
            Field::expr("from", "From", from, ""),
            Field::expr("to", "To", to, ""),
            Field::section("section_stack_options", "Options", true, vec![Field::toggle("extrude", "Extrude slabs", extrude)]),
        ],
        Kind::DeleteFaces { heal } => {
            vec![Field::section("delete_face_options", "Options", true, vec![Field::toggle("heal", "ui.delete_face_heal", heal)])]
        }
        Kind::Stock { margin } => vec![Field::expr("margin", "Margin", margin, "")],
        Kind::OffsetFaces { distance } => vec![Field::expr("distance", "Distance", distance, "")],
        Kind::TransformFace { translate, axis, custom_axis, angle, explicit_pivot, origin } => {
            let custom = *axis == 3;
            let mut fields = Vec::new();
            for ((id, label), value) in [("dx", "X Distance"), ("dy", "Y Distance"), ("dz", "Z Distance")].into_iter().zip(translate) {
                fields.push(Field::expr(id, label, value, ""));
            }
            fields.push(Field::segments("axis", "Axis", axis, &["X", "Y", "Z", "Custom"], &[]));
            if custom {
                for ((id, label), value) in [("axis_x", "X"), ("axis_y", "Y"), ("axis_z", "Z")].into_iter().zip(custom_axis) {
                    fields.push(Field::text(id, label, value, ""));
                }
            }
            fields.push(Field::expr("angle", "Angle", angle, ""));
            if *explicit_pivot {
                for ((id, label), value) in
                    [("pivot_x", "ui.transform_face.pivot_x"), ("pivot_y", "ui.transform_face.pivot_y"), ("pivot_z", "ui.transform_face.pivot_z")]
                        .into_iter()
                        .zip(origin)
                {
                    fields.push(Field::expr(id, label, value, ""));
                }
            }
            fields
        }
        Kind::Midplane { other_bisector } => vec![Field::toggle("other_bisector", "ui.midplane_other_bisector", other_bisector)],
        Kind::OffsetPlane { .. }
        | Kind::TangentPlane { .. }
        | Kind::ReplaceFace
        | Kind::Remove
        | Kind::ChatContext
        | Kind::PluginPick { .. }
        | Kind::Construct { t: None, .. } => Vec::new(),
        // Each controller listed here supplies its fields through its family module.
        // Classify new dialog kinds explicitly so they cannot inherit an empty form.
        Kind::Shell { .. }
        | Kind::AnglePlane { .. }
        | Kind::Sketch
        | Kind::ScaleInk { .. }
        | Kind::EditInk { .. }
        | Kind::Extrude { .. }
        | Kind::Revolve { .. }
        | Kind::Fillet { .. }
        | Kind::Mirror
        | Kind::PatternRect { .. }
        | Kind::PatternCirc { .. }
        | Kind::Loft { .. }
        | Kind::Sweep { .. }
        | Kind::ConstructAuto { .. }
        | Kind::Split { .. }
        | Kind::Thread { .. }
        | Kind::BoundaryFill { .. }
        | Kind::Align { .. }
        | Kind::ScanAlign { .. }
        | Kind::PathPattern { .. }
        | Kind::PartingDraft { .. }
        | Kind::Material { .. }
        | Kind::Section { .. }
        | Kind::Measure { .. }
        | Kind::Move { .. }
        | Kind::Hole { .. }
        | Kind::Primitive { .. }
        | Kind::Combine { .. }
        | Kind::FingerJoint { .. }
        | Kind::EditParam { .. }
        | Kind::Rename { .. }
        | Kind::RenameGroup { .. }
        | Kind::ConfirmDelete { .. }
        | Kind::Assembly { .. }
        | Kind::Sheet { .. }
        | Kind::Surface { .. }
        | Kind::SaveMesh { .. }
        | Kind::ViewNavigator { .. }
        | Kind::UrdfExport { .. }
        | Kind::SdfExport(_)
        | Kind::StepExport { .. }
        | Kind::ViewDxf { .. }
        | Kind::InsertDrawing { .. }
        | Kind::InsertAirfoil { .. }
        | Kind::ShaftSpline { .. }
        | Kind::InsertDesign { .. }
        | Kind::Plastic { .. }
        | Kind::Frame { .. }
        | Kind::EndCap { .. }
        | Kind::EndPlate { .. }
        | Kind::Weld { .. }
        | Kind::Dogbone { .. }
        | Kind::Cam(_)
        | Kind::TabSlot { .. }
        | Kind::CellGrid { .. }
        | Kind::LivingHinge { .. }
        | Kind::RotateMember { .. }
        | Kind::FrameTrim { .. }
        | Kind::Gusset { .. }
        | Kind::FramePlate { .. }
        | Kind::CapturePosition { .. }
        | Kind::Appearance { .. }
        | Kind::Motion { .. }
        | Kind::Package(_)
        | Kind::Part { .. }
        | Kind::PartSize { .. }
        | Kind::Pulley { .. }
        | Kind::Tspline { .. }
        | Kind::TsplineEdit { .. }
        | Kind::Gear(_)
        | Kind::Generator(_)
        | Kind::Note(_)
        | Kind::ModelGdt(_)
        | Kind::Text { .. }
        | Kind::TextMove { .. }
        | Kind::SketchModify { .. }
        | Kind::SketchIntersect { .. }
        | Kind::SketchProject { .. } => return None,
        // Its own pages, above (`arrange_fields`).
        Kind::Arrange { .. } => return None,
    })
}

/// Arrange, as Fusion's: Objects and Envelopes tabs. Objects: the solver with the parts' pick box
/// under it, the global turns, copies and quantity, a table row for each picked body (named for
/// it, in pick order: quantity, turns, priority, filler), the picked faces' side and part-in-part.
/// Envelopes: what to arrange on (picked faces and sketch profiles, or sheets of a size on a plane)
/// with its pick box, then partial arranging, clearance, flip, grain and the spacing.
fn arrange_fields(d: &mut Dialog) -> Vec<Field<'_>> {
    use solidcraft_ui_intent::form::Cell;
    let Dialog { kind, inputs, extra, preview_enabled, .. } = d;
    // A component's row is named for its placement (`dialogs_dense` writes the names).
    let labels = extra.get("arrange_labels").cloned().unwrap_or_default();
    let names: Vec<String> = inputs
        .first()
        .map(|i| super::arrange_keys(&i.items))
        .unwrap_or_default()
        .into_iter()
        .map(|key| labels.get(&key).and_then(|v| v.as_str()).map(str::to_string).unwrap_or(key))
        .collect();
    let Kind::Arrange {
        page,
        solver,
        part_in_part,
        turns,
        copies,
        quantity,
        rows,
        face,
        on,
        width,
        length,
        sheets,
        partial,
        clearance,
        flip,
        grain,
        frame,
        spacing,
        height,
        tip,
        auto_preview,
        previewed,
        preview_clicked,
        on_face,
        on_plane,
        clear_parts,
        clear_envelopes,
        envelope_rows,
    } = kind
    else {
        return Vec::new();
    };
    // Auto Preview off: Preview shows the arrangement for the settings it was pressed with, and a
    // change takes it away again, as Fusion's does.
    // The lists' clear-all buttons, pressed last frame.
    if std::mem::take(clear_parts)
        && let Some(input) = inputs.first_mut()
    {
        input.items.clear();
        rows.clear();
    }
    if std::mem::take(clear_envelopes)
        && let Some(input) = inputs.get_mut(2)
    {
        input.items.clear();
        envelope_rows.clear();
    }
    let fingerprint = format!(
        "{solver} {part_in_part} {turns} {copies} {quantity} {rows:?} {face} {on} {height} {tip} {width} {length} {sheets} {partial} \
         {clearance} {flip} {grain} {frame} {spacing} {:?}",
        inputs.iter().map(|input| &input.items).collect::<Vec<_>>()
    );
    if *preview_clicked {
        *preview_clicked = false;
        *previewed = Some(fingerprint.clone());
    }
    *preview_enabled = *auto_preview || previewed.as_deref() == Some(fingerprint.as_str());
    // A round button pressed picks its choice; pressing the chosen one keeps it.
    if *on == 0 && *on_plane {
        *on = 1;
    } else if *on == 1 && *on_face {
        *on = 0;
    }
    (*on_face, *on_plane) = (*on == 0, *on == 1);
    rows.resize_with(names.len(), Default::default);
    for (k, (row, name)) in rows.iter_mut().zip(names).enumerate() {
        row.id = format!("arrange_row_{k}");
        row.body = name;
    }
    let objects = *page == 0;
    let true_shape = matches!(*solver, 1 | 3);
    // The 3D solver fills a volume on a plane, so its Envelopes tab has no faces to pick.
    let three_d = *solver >= 2;
    let boxes_3d = *solver == 2;
    let mut out = vec![Field::segments("arrange_page", "", page, &super::ARRANGE_PAGES, &["arrange_tab_objects", "arrange_tab_envelopes"]).as_tabs()];
    if objects {
        out.push(Field::choice("arrange_solver", "Solver Type", solver, &super::ARRANGE_SOLVERS).reveals(&[super::ARRANGE_OBJECTS]));
        out.push(Field::choice("arrange_turns", "Global Rotation", turns, &super::ARRANGE_TURNS));
        out.push(Field::toggle("arrange_copies", "Create Copies", copies).with_help(tr!("arrange.copies_tip")));
        out.push(Field::text("arrange_quantity", "Global Quantity", quantity, "1"));
        let table_rows = rows
            .iter_mut()
            .map(|row| {
                let super::ArrangeRow { id, body, quantity, turns, priority, filler } = row;
                (
                    id.clone(),
                    vec![
                        Cell::Label(body.as_str()),
                        Cell::Text { value: quantity, placeholder: "Global" },
                        Cell::Choice { selected: turns, options: &super::ARRANGE_ROW_TURNS },
                        Cell::Text { value: priority, placeholder: "0" },
                        Cell::Check(filler),
                    ],
                )
            })
            .collect();
        out.push(Field::table("arrange_parts", &super::ARRANGE_COLUMNS, table_rows, "Pick the parts to arrange").with_clear(clear_parts));
        out.push(Field::control(
            "arrange_face",
            solidcraft_ui_intent::form::Control::Icons {
                leading: None,
                label: "Objects Selected by Face",
                labels: &super::ARRANGE_FACE,
                icons: &super::ARRANGE_FACE_ICONS,
                selected: face,
                off: None,
            },
        ));
        out.push(
            Field::toggle("arrange_part_in_part", "Allow Part-in-Part", part_in_part).enabled(true_shape).with_help(tr!("arrange.part_in_part_tip")),
        );
        if boxes_3d {
            out.push(Field::toggle("arrange_tip", "Rotate About X and Y", tip).with_help(tr!("arrange.tip_tip")));
        }
    } else {
        let plane = three_d || *on == 1;
        // Fusion's two round buttons, the pick box under them.
        let mut arrange_on = vec![
            Field::toggle("arrange_on_faces", "Sketch/Face", on_face).enabled(!three_d).with_help(tr!("arrange.on_faces_tip")),
            Field::toggle("arrange_on_plane", "Plane", on_plane).enabled(!three_d).with_help(tr!("arrange.on_plane_tip")).reveals(if plane {
                &[super::ARRANGE_ON]
            } else {
                &[super::ARRANGE_ENVELOPES]
            }),
        ];
        // The picked faces and profiles listed under their pick box, as Fusion lists them.
        if !plane {
            let listed = envelope_rows
                .iter()
                .enumerate()
                .map(|(k, name)| (format!("arrange_envelope_{k}"), vec![solidcraft_ui_intent::form::Cell::Label(name.as_str())]))
                .collect();
            arrange_on.push(
                Field::table("arrange_envelopes", &super::ARRANGE_ENVELOPE_COLUMNS, listed, "Pick faces or sketch profiles")
                    .with_clear(clear_envelopes),
            );
        }
        if plane {
            arrange_on.extend([
                Field::positive("width", "Width", width, "").with_quantity(Quantity::Length),
                Field::positive("length", "Length", length, "").with_quantity(Quantity::Length),
                Field::text("sheets", "Envelopes", sheets, "1"),
            ]);
        }
        if three_d {
            arrange_on.push(Field::positive("height", "Height", height, "").with_quantity(Quantity::Length));
        }
        arrange_on.extend([
            Field::toggle("partial", "Allow Partial Arrange", partial).with_help(tr!("arrange.partial_tip")),
            Field::expr("clearance", "Placement Clearance", clearance, "").with_quantity(Quantity::Length),
            // Fusion's flip arrow: a button that stays pressed while the envelopes are flipped.
            Field::control(
                "flip",
                solidcraft_ui_intent::form::Control::Toggles { label: "Flip Envelope(s)", items: vec![("Flip Envelope(s)", "arrange_flip", flip)] },
            )
            .with_help(tr!("arrange.flip_tip")),
            Field::expr("grain", "Grain Direction", grain, "").with_quantity(Quantity::Angle),
        ]);
        out.push(Field::section("arrange_on_section", "Arrange On", true, arrange_on));
        out.push(Field::section(
            "arrange_spacing",
            "Spacing",
            true,
            vec![
                Field::expr("frame", "Frame Width", frame, "").with_quantity(Quantity::Length),
                Field::expr("spacing", "Object Spacing", spacing, "").with_quantity(Quantity::Length),
            ],
        ));
    }
    // At the foot of both pages, as Fusion's: Auto Preview, and Preview while it is off.
    let manual = !*auto_preview;
    out.push(Field::toggle("arrange_auto_preview", "Auto Preview", auto_preview).with_help(tr!("arrange.auto_preview_tip")));
    if manual {
        out.push(Field::action("arrange_preview", "Preview", true, preview_clicked));
    }
    out
}
