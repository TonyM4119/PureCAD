//! PureCAD's turning (CAM phase 3): a setup may save `turning` (Fusion's Operation Type Turning:
//! the spindle axis, the bar or tube stock, the chuck's clearance, the lathe's post, the top
//! spindle speed and the turning operations: face, profile roughing and finishing of the outside
//! and the bore, groove, part-off, thread and chamfer), and the CAM plan may save `lathe_tools`
//! (the design's lathe tools by turret station: insert, nose radius, hand, widths, pitch range).
//!
//! An older design has neither: every setup is a milling setup and the lathe tool library is
//! empty, so nothing needs rewriting as it opens. The last release opens a design that has them
//! with the newer-format warning and keeps what it cannot read when it saves
//! (`crates/doc/src/newer_file.rs`).
