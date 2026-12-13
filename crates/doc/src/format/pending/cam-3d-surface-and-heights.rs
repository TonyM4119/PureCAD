//! CAM 3D operations (`cam.setups[].operations[].kind.type` `surface3d`: `method` pocket, adaptive,
//! parallel, contour, steep_shallow, horizontal, radial or spiral; `stepover`, `angle`, `slope`,
//! `center` and `depth`), and more references for an operation's heights
//! (`cam.setups[].operations[].heights.*.from`): `clearance_height`, `feed_height`,
//! `bottom_height`, `fixture_top`, `fixture_bottom`, and `disabled` for the feed height.
//!
//! Older designs have none of them and read as before. The last release opens a design that has
//! them with a warning about the newer format; it cannot read an operation of a new kind or a
//! height measured from a new reference, so it leaves the design's CAM section out (named in the
//! warning) and puts it back as it was when the design is saved.
