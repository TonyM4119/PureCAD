//! CAM operations of six new kinds (`cam.setups[].operations[].kind.type`): `bore` (`sketch`,
//! `depth`, `pitch`), `circular` (`sketch`, `depth`, `boss`, `stepover`), `thread` (`sketch`,
//! `depth`, `pitch`, `external`, `left_hand`), `slot` and `trace` (`geometry`, `depth`, a trace's
//! `side`) and `chamfer` (`geometry`, `side`, `width`, `tip_offset`); and a drilling
//! operation's `cycle` (`drill`, `chip_break`, `dwell` with `seconds`, `tap` with `pitch` and `left_hand`,
//! `bore` with `dwell`) and `hole_diameter` (hole selection: the model's holes of that diameter
//! instead of the sketch's circles); and a setup's `patterns` (`name`, `operations` by id, `kind`
//! linear or grid, `order`, `skipped`, `work_offsets`) and `manual` NC blocks (`name`, `before`
//! an operation id, `lines`).
//!
//! Older designs have none of them and read as before: a drilling operation without a `cycle`
//! drills. The last release opens a design that has them with a warning about the newer format;
//! it cannot read an operation of a new kind, so it leaves the design's CAM section out (named in
//! the warning) and puts it back as it was when the design is saved. A drilling operation with
//! another cycle and no new kind beside it opens there as drilling, its cycle kept for the save.
//! Patterns and manual NC are kept for the save the same way; that release posts without them.
