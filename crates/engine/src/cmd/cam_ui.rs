//! The Manufacture workspace's ribbon (PureCAD): CAM commands that have their place on the
//! ribbon before they work.
//!
//! Every entry here is planned: it is drawn faded, says it is coming soon, and refuses to run, so
//! JSON and the ribbon agree. The CAM engine (toolpaths, simulation and post-processors) arrives
//! in a later round and replaces these entries one by one with working commands of the same id.
//! Ids follow `cam.<group>.<operation>`; the tab and group names are the ribbon's (`workspace.rs`,
//! `MANUFACTURE_TABS`).

use super::CommandSpec;

/// Registered but not built yet: faded on the ribbon, refused when run.
macro_rules! cam_planned {
    ($id:literal, $label:literal) => {
        CommandSpec::new($id, $label, |_, _| {
            Err(crate::EngineError::Other(concat!($label, " is coming soon: Manufacture is still being built").into()))
        })
        .enabled(|_| Err("Coming soon: Manufacture is still being built".into()))
        .planned("manufacture")
    };
}

const MILLING: &str = "CAM MILLING";

pub static COMMANDS: &[CommandSpec] = &[
    // SETUP
    cam_planned!("cam.setup.new", "New Setup").at(MILLING, "SETUP").icon("cam_setup"),
    cam_planned!("cam.nc_program.new", "Create NC Program").at(MILLING, "SETUP").icon("cam_nc_program"),
    cam_planned!("cam.folder.new", "New Folder").at(MILLING, "SETUP").icon("cam_new_folder"),
    cam_planned!("cam.pattern.new", "New Pattern").at(MILLING, "SETUP").icon("cam_pattern"),
    cam_planned!("cam.manual_nc", "Manual NC").at(MILLING, "SETUP").icon("cam_manual_nc"),
    cam_planned!("cam.probe_wcs", "Probe WCS").at(MILLING, "SETUP").icon("cam_probe_wcs"),
    cam_planned!("cam.data.insert", "Insert Manufacturing Data").at(MILLING, "SETUP").icon("cam_insert_data"),
    cam_planned!("cam.model.new", "Create Manufacturing Model").at(MILLING, "SETUP").icon("cam_manufacturing_model"),
    // 2D
    cam_planned!("cam.2d.adaptive", "2D Adaptive Roughing").at(MILLING, "2D").icon("cam_2d_adaptive"),
    cam_planned!("cam.2d.pocket", "2D Offset Roughing (Pocket)").at(MILLING, "2D").icon("cam_2d_pocket"),
    cam_planned!("cam.2d.face", "Face").at(MILLING, "2D").icon("cam_face"),
    cam_planned!("cam.2d.contour", "2D Contour").at(MILLING, "2D").icon("cam_2d_contour"),
    cam_planned!("cam.2d.slot", "Slot").at(MILLING, "2D").icon("cam_slot"),
    cam_planned!("cam.2d.trace", "Trace").at(MILLING, "2D").icon("cam_trace"),
    cam_planned!("cam.2d.thread", "Thread").at(MILLING, "2D").icon("cam_thread"),
    cam_planned!("cam.2d.bore", "Bore").at(MILLING, "2D").icon("cam_bore"),
    cam_planned!("cam.2d.circular", "Circular").at(MILLING, "2D").icon("cam_circular"),
    cam_planned!("cam.2d.engrave", "Engrave").at(MILLING, "2D").icon("cam_engrave"),
    cam_planned!("cam.2d.chamfer", "2D Chamfer").at(MILLING, "2D").icon("cam_2d_chamfer"),
    // 3D
    cam_planned!("cam.3d.adaptive", "3D Adaptive Roughing").at(MILLING, "3D").icon("cam_3d_adaptive"),
    cam_planned!("cam.3d.pocket", "3D Offset Roughing (Pocket)").at(MILLING, "3D").icon("cam_3d_pocket"),
    cam_planned!("cam.3d.roughing_3plus2", "3+2 Roughing").at(MILLING, "3D").icon("cam_3d_tilted"),
    cam_planned!("cam.3d.steep_shallow", "Steep and Shallow").at(MILLING, "3D").icon("cam_steep_shallow"),
    cam_planned!("cam.3d.flat", "Flat").at(MILLING, "3D").icon("cam_flat"),
    cam_planned!("cam.3d.parallel", "Parallel").at(MILLING, "3D").icon("cam_parallel"),
    cam_planned!("cam.3d.scallop", "Scallop").at(MILLING, "3D").icon("cam_scallop"),
    cam_planned!("cam.3d.contour", "3D Contour").at(MILLING, "3D").icon("cam_3d_contour"),
    cam_planned!("cam.3d.ramp", "Ramp").at(MILLING, "3D").icon("cam_ramp"),
    cam_planned!("cam.3d.pencil", "Pencil").at(MILLING, "3D").icon("cam_pencil"),
    cam_planned!("cam.3d.horizontal", "Horizontal").at(MILLING, "3D").icon("cam_horizontal"),
    cam_planned!("cam.3d.spiral", "Spiral").at(MILLING, "3D").icon("cam_spiral"),
    cam_planned!("cam.3d.radial", "Radial").at(MILLING, "3D").icon("cam_radial"),
    cam_planned!("cam.3d.morphed_spiral", "Morphed Spiral").at(MILLING, "3D").icon("cam_morphed_spiral"),
    cam_planned!("cam.3d.project", "Project").at(MILLING, "3D").icon("cam_project"),
    cam_planned!("cam.3d.blend", "Blend").at(MILLING, "3D").icon("cam_blend"),
    cam_planned!("cam.3d.morph", "Morph").at(MILLING, "3D").icon("cam_morph"),
    cam_planned!("cam.3d.corner", "Corner").at(MILLING, "3D").icon("cam_corner"),
    cam_planned!("cam.3d.flow", "Flow").at(MILLING, "3D").icon("cam_flow"),
    cam_planned!("cam.3d.deburr", "Deburr").at(MILLING, "3D").icon("cam_deburr"),
    cam_planned!("cam.3d.geodesic", "Geodesic").at(MILLING, "3D").icon("cam_geodesic"),
    // DRILLING
    cam_planned!("cam.drill", "Drill").at(MILLING, "DRILLING").icon("cam_drill"),
    cam_planned!("cam.drill.recognize", "Hole Recognition").at(MILLING, "DRILLING").icon("cam_hole_recognition"),
    // MULTI-AXIS
    cam_planned!("cam.multi_axis.rotary_pocket", "Rotary Offset Roughing (Pocket)").at(MILLING, "MULTI-AXIS").icon("cam_rotary_pocket"),
    cam_planned!("cam.multi_axis.roughing", "Multi-Axis Roughing").at(MILLING, "MULTI-AXIS").icon("cam_multi_axis_roughing"),
    cam_planned!("cam.multi_axis.swarf", "Swarf").at(MILLING, "MULTI-AXIS").icon("cam_swarf"),
    cam_planned!("cam.multi_axis.advanced_swarf", "Advanced Swarf").at(MILLING, "MULTI-AXIS").icon("cam_advanced_swarf"),
    cam_planned!("cam.multi_axis.contour", "Multi-Axis Contour").at(MILLING, "MULTI-AXIS").icon("cam_multi_axis_contour"),
    cam_planned!("cam.multi_axis.rotary_parallel", "Rotary Parallel").at(MILLING, "MULTI-AXIS").icon("cam_rotary_parallel"),
    cam_planned!("cam.multi_axis.rotary_contour", "Rotary Contour").at(MILLING, "MULTI-AXIS").icon("cam_rotary_contour"),
    cam_planned!("cam.multi_axis.finishing", "Multi-Axis Finishing").at(MILLING, "MULTI-AXIS").icon("cam_multi_axis_finishing"),
    // MODIFY
    cam_planned!("cam.toolpath.trim", "Trim").at(MILLING, "MODIFY").icon("cam_trim"),
    cam_planned!("cam.toolpath.delete_passes", "Delete Passes").at(MILLING, "MODIFY").icon("cam_delete_passes"),
    cam_planned!("cam.toolpath.leads_links", "Leads and Links").at(MILLING, "MODIFY").icon("cam_leads_links"),
    cam_planned!("cam.tool.replace", "Replace Tool").at(MILLING, "MODIFY").icon("cam_tool_replace"),
    cam_planned!("cam.toolpath.entry_positions", "Move Entry Positions").at(MILLING, "MODIFY").icon("cam_entry_positions"),
    // ACTIONS
    cam_planned!("cam.generate", "Generate").at(MILLING, "ACTIONS").icon("cam_generate"),
    cam_planned!("cam.simulate", "Simulate").at(MILLING, "ACTIONS").icon("cam_simulate"),
    cam_planned!("cam.simulate.machine", "Simulate with Machine").at(MILLING, "ACTIONS").icon("cam_simulate_machine"),
    cam_planned!("cam.post", "Post Process").at(MILLING, "ACTIONS").icon("cam_post"),
    cam_planned!("cam.setup_sheet", "Setup Sheet").at(MILLING, "ACTIONS").icon("cam_setup_sheet"),
    cam_planned!("cam.machining_time", "Machining Time").at(MILLING, "ACTIONS").icon("cam_machining_time"),
    // MANAGE
    cam_planned!("cam.form_mill", "Form Mill").at(MILLING, "MANAGE").icon("cam_form_mill"),
    cam_planned!("cam.solid_holder", "Solid Holder").at(MILLING, "MANAGE").icon("cam_solid_holder"),
    cam_planned!("cam.tools", "Tool Library").at(MILLING, "MANAGE").icon("cam_tool_library"),
    cam_planned!("cam.stock_materials", "Stock Materials Library").at(MILLING, "MANAGE").icon("cam_stock_materials"),
    cam_planned!("cam.machines", "Machine Library").at(MILLING, "MANAGE").icon("cam_machine_library"),
    cam_planned!("cam.posts", "Post Library").at(MILLING, "MANAGE").icon("cam_post_library"),
    cam_planned!("cam.templates", "Template Library").at(MILLING, "MANAGE").icon("cam_template_library"),
    cam_planned!("cam.tasks", "Task Manager").at(MILLING, "MANAGE").icon("cam_task_manager"),
    cam_planned!("cam.defaults.export", "Export Defaults").at(MILLING, "MANAGE").icon("cam_export_defaults"),
    cam_planned!("cam.defaults.import", "Import Defaults").at(MILLING, "MANAGE").icon("cam_import_defaults"),
    cam_planned!("cam.defaults.reset", "Reset Defaults").at(MILLING, "MANAGE").icon("cam_reset_defaults"),
];

#[cfg(test)]
mod tests {
    #[test]
    fn manufacture_entries_are_planned_and_change_nothing() {
        let mut session = crate::Session::new(Default::default());
        let before = serde_json::to_value(&session.doc).unwrap();
        for command in super::COMMANDS {
            assert!(command.id.starts_with("cam."), "{}", command.id);
            assert_eq!(command.tab, "CAM MILLING", "{}", command.id);
            assert!(command.planned.is_some(), "{}", command.id);
            assert!(!command.info(&session).enabled, "{}", command.id);
            assert!((command.run)(&mut session, &serde_json::json!({})).is_err(), "{}", command.id);
        }
        assert_eq!(serde_json::to_value(&session.doc).unwrap(), before);
    }
}
