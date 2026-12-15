//! A CAM operation can keep its own `tool_orientation`: which way its tool axis points
//! (`orientation`: setup, model, z_x, z_y, x_y or coordinate_system, with the axis picks `first`
//! and `second`, their `flip_first` and `flip_second`, or a coordinate system's `placement`) and
//! where its origin is (`origin`: setup, model_origin, point, stock_box or model_box, with
//! `box_point` or `origin_pick`).
//!
//! It is optional and left out when the operation uses the setup's axes, so older designs read
//! as before. The last release opens a design that has it with a warning about the newer format
//! and keeps what it cannot read for the next save.
