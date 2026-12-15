//! A face operation's stock contours (`cam.setups[].operations[].kind.stock_contours`, type
//! `face`): Fusion's Stock Contours, the sketch profiles and chains on the model where the material
//! to face is, saved as an operation's `geometry` is (`sketch`, `profiles`, `chains`). With them
//! the face cuts only over that material.
//!
//! Older designs have none and read as before: the whole stock is faced. The last release opens a
//! design that has them with a warning about the newer format and ignores the field, so it faces
//! the whole stock; saving there drops it.
//!
//! Also two more references for an operation's heights (`heights.*.from`): `hole_top` (the
//! circles' plane) and `hole_bottom` (the operation's depth under the stock's top), for bore,
//! circular and thread. The last release cannot read a height measured from them, so it leaves
//! the design's CAM section out (named in its warning) and puts it back as it was on save.
//!
//! And an operation's `linking.transition` (Fusion's Transition Type: `no_contact`,
//! `straight_line`, `shortest_path` or `smooth`) and `linking.extend_before_retract`, used by a
//! face. A face without a transition (every older design) links its rows as before: straight
//! across, staying down. The last release ignores both.
//!
//! And a CAM tool's `presets` (named feeds and speeds: `name`, `spindle_rpm`, `feed`,
//! `plunge_feed`, and optionally `ramp_feed`, `lead_in_feed`, `lead_out_feed`, `transition_feed`,
//! `stepover`, `stepdown` and `coolant`) and `holder` (`name`, `diameter`, `length`), in the
//! design's tools and its operations' tools. Older designs have none. The last release ignores
//! them and drops them on save.
