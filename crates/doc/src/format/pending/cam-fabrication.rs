//! Fabrication (laser, plasma and waterjet cutting). A CAM setup can keep `cutting` (Fusion's
//! Operation Type Cutting: the Arrange feature and sheet it cuts, and its cutting post's choices);
//! a CAM tool the `laser`, `plasma` and `waterjet` shapes with its cutting data (`cutting`: pierce
//! and cut heights, pierce time, lead lengths, a plasma torch's current and consumables, a
//! laser's power); and an operation the `profile_cut` type (2D Profile for cutting: its outlines,
//! `compensation`, `lead_in`, `lead_out`, `pierce_clearance` and `small_holes`).
//!
//! Every one is new and left out when unset, so older designs read as before (milling setups and
//! tools). The last release opens a design that has them with a warning about the newer format
//! and keeps what it cannot read for the next save.
