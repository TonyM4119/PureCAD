//! A design can hold PureCAD's Arrange feature (`kind: arrange`): bodies laid flat on a plane and
//! packed on sheets of a set size (`items`, `plane`, `width`, `length`, `frame`, `spacing`, and
//! when set `clearance`, `turns` and `sheets`).
//!
//! Older designs have none and read as before. The last release opens a design that has one with
//! a warning about the newer format, and keeps the feature it cannot read for the next save.
