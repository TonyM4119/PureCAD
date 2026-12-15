//! CAM phase 2, 3D finishing (PureCAD): two more 3D methods, `scallop` and `pencil`
//! (`cam.setups[].operations[].kind.method`); a 3D operation's `options` (`kind.options`:
//! overlap, shallow scallop passes, the pencil's bitangency angle and stepovers, radial and spiral
//! radii and angles, rest machining and the machining boundary, see `crates/doc/src/cam_3d.rs`);
//! and a tool shape, `tapered_mill` (`cam.tools[].shape`, its taper in `tip_angle`).
//!
//! Older designs have none of them and read as before: a 3D operation without `options` has every
//! default. The last release opens a design that has them with a warning about the newer format;
//! it cannot read the new methods, `options` or the tool shape, so it leaves the design's CAM
//! section out (named in the warning) and puts it back as it was when the design is saved.
