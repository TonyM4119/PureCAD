//! A CAM setup's post settings can keep `techno`, the Techno HDS post's own properties:
//! `park_at_end`, `park_machine_coordinates` and `park` (the end park position, mm). Only the
//! Techno HDS post reads them.
//!
//! They are left out when at their defaults (no park), so older designs read and post as before.
//! The last release opens a design that has them with a warning about the newer format and keeps
//! what it cannot read for the next save.
