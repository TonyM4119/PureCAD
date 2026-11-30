//! A CAM setup can keep work axes picked on the model or a component (`wcs`: its `mode`, the
//! `first` and `second` picks and their flips, or a component's `placement`), its origin on the
//! design's origin (`origin_on: model_origin`) or on a picked vertex, edge or face (`origin_pick`), and fixture bodies (`fixtures`, with
//! `fixture_radial` and `fixture_axial` clearances). Its stock can be a relative cylinder or
//! tube, the box of a bounding solid or the preceding setup's stock (`stock.mode`), with an
//! `offset_mode`, a `round_up` size, the model's `position` in a fixed stock, a fixed box on the
//! origin (`ground`), a cylinder's `axis` and the stock's `material`. Its program can run in
//! several work offsets (`program.work_offsets`, `program.by_operation`). A tool can keep a
//! `stepdown`, a `ramp_spindle_speed`, a `transition_feed` and its `coolant`.
//!
//! Every one is optional and left out when unset, so older designs read as before. The last
//! release opens a design that has them with a warning about the newer format and keeps what it
//! cannot read for the next save.
