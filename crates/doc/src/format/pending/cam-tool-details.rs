//! A CAM tool (the design's library's, and an operation's copy) can keep more of what a tool
//! library holds: `vendor`, `product_id` and `comment`; the bull nose and V-bit shapes
//! (`bull_nose`, `v_bit`) with `corner_radius`, `tip_angle` and `tip_diameter`; `shaft_diameter`,
//! `overall_length`, `length_below_holder` and `shoulder_length`; `ramp_feed`, `ramp_angle` and
//! `stepover`; and `length_offset` and `diameter_offset`. An operation can keep its linking
//! (`linking`: climb or conventional `direction`, a ramp or helix `entry`, a contour's `lead`),
//! and a feed height (`heights.feed`, measured from the top or retract height too). Linking
//! can keep `lead_out`, `vertical_radius`, `keep_tool_down`, `lift_height` and `safe_distance`;
//! an operation's `passes` keep `tolerance`, `compensation`, `roughing` and `finishing` passes,
//! `finish_feed`, `repeat_finishing` and `finishing_step_down`; a tool its `lead_in_feed` and
//! `lead_out_feed`.
//!
//! Every one is optional and left out when unset, so older designs read as before. The last
//! release opens a design that has them with a warning about the newer format and keeps what it
//! cannot read for the next save.
