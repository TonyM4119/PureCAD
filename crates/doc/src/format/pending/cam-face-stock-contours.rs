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
