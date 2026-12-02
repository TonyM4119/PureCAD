//! A design can keep `cam`: PureCAD's Manufacture workspace's setups (the bodies, the stock box
//! with its offsets, the work origin, the post-processor and the program) and their operations
//! (face, contour, pocket, adaptive clearing and drilling, with their tools and depths and the
//! sketch profiles they cut). Toolpaths are never saved: they are generated from these.
//!
//! An older design is not rewritten: without `cam` it has no setups, as before. The last release
//! opens a design that has it with a warning about the newer format, shows the model as it is,
//! and keeps the setups it cannot read for the next save.
