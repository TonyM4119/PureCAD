//! PureCAD's Manufacture workspace: CAM's ribbon and browser over Design's model view.
//!
//! The workspace is presentation only: it is shown while the ribbon is on one of its tabs
//! ([`crate::workspace::MANUFACTURE_TABS`]), keeps nothing in the design, and leaves the model,
//! the selection and the camera as they are. Its commands are registered by the engine
//! (`cam_ui.rs`); until the CAM engine arrives they are planned, so they are faded and say they
//! are coming soon.

use crate::SolveApp;

/// Whether the Manufacture workspace is shown.
pub fn active(app: &SolveApp) -> bool {
    crate::workspace::manufacture_tab(&app.ui.tab)
}

/// Shows the Manufacture workspace on its Milling tab. Like Drawing, it waits for the current
/// operation (a sketch, a tool or a dialog) to finish first.
pub fn enter(app: &mut SolveApp) -> Result<(), String> {
    if active(app) {
        return Ok(());
    }
    if app.session.active_sketch.is_some() || app.tool.is_some() || app.dialog.is_some() || app.file_load.busy() {
        return Err(tr!(app, "workspace_focus.finish_operation").into());
    }
    app.ui.tab = "CAM MILLING".into();
    app.ui.ribbon_context = None;
    app.ui.sketch_return_tab = None;
    Ok(())
}

/// Goes back to Design's ribbon when Manufacture is shown; does nothing otherwise.
pub fn leave(app: &mut SolveApp) {
    if active(app) {
        app.ui.tab = "MODEL".into();
        app.ui.ribbon_context = None;
        crate::workspace::sync_context(app);
    }
}

/// Why a Manufacture tab can't be opened yet, or `None` when it can.
pub fn tab_unavailable(app: &SolveApp, tab: &str) -> Option<String> {
    crate::workspace::MANUFACTURE_TABS_COMING.contains(&tab).then(|| tr!(app, "manufacture.tab_coming").to_string())
}

#[cfg(test)]
mod tests {
    use crate::scenario::Harness;

    /// The Workspace menu lists Manufacture right under Design; entering it shows the CAM tabs
    /// on Milling, and Design brings the model's tabs back.
    #[test]
    fn manufacture_is_entered_from_the_workspace_menu_and_left_for_design() {
        let mut h = Harness::new();
        let items = crate::context_menu::items(&h.app, &crate::context_menu::Target::Workspace);
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        let design = ids.iter().position(|id| *id == "ui.workspace.design").unwrap();
        assert_eq!(ids.get(design + 1), Some(&"ui.workspace.manufacture"), "{ids:?}");

        crate::workspace::enter(&mut h.app, "manufacture").unwrap();
        assert!(super::active(&h.app));
        assert_eq!(h.app.ui.tab, "CAM MILLING");
        assert_eq!(crate::workspace::visible_tabs(&h.app), crate::workspace::MANUFACTURE_TABS);
        h.frames(2);
        assert!(h.widget("Milling").is_some());

        crate::workspace::enter(&mut h.app, "design").unwrap();
        assert!(!super::active(&h.app));
        assert!(crate::workspace::visible_tabs(&h.app).contains(&"MODEL"));
    }

    /// Only Milling opens for now; the other CAM tabs are listed but say they are coming.
    #[test]
    fn only_milling_opens_and_the_other_cam_tabs_are_coming() {
        let mut h = Harness::new();
        crate::workspace::enter(&mut h.app, "manufacture").unwrap();
        assert_eq!(super::tab_unavailable(&h.app, "CAM MILLING"), None);
        for tab in crate::workspace::MANUFACTURE_TABS_COMING {
            assert!(super::tab_unavailable(&h.app, tab).is_some(), "{tab}");
        }
    }

    /// The Manufacture buttons the CAM engine runs work; every other one is planned: faded,
    /// coming soon, and changing nothing.
    #[test]
    fn manufacture_buttons_work_or_are_planned() {
        const WORKING: &[&str] = &[
            "cam.setup.new",
            "cam.2d.face",
            "cam.2d.contour",
            "cam.2d.pocket",
            "cam.2d.adaptive",
            "cam.drill",
            "cam.generate",
            "cam.post",
            "cam.machining_time",
        ];
        let mut h = Harness::new();
        crate::workspace::enter(&mut h.app, "manufacture").unwrap();
        let before = serde_json::to_value(&h.app.session.doc).unwrap();
        for command in solidcraft_engine::command_specs().into_iter().filter(|c| c.tab == "CAM MILLING") {
            assert_eq!(crate::toolbar::coming_soon(&h.app, command), !WORKING.contains(&command.id), "{}", command.id);
        }
        assert_eq!(serde_json::to_value(&h.app.session.doc).unwrap(), before);
    }
}
