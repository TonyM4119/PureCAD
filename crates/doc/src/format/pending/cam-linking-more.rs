//! A CAM operation's lead can keep its arc's `sweep` (degrees) and a `perpendicular` straight
//! part; its linking a `high_feed` mode and `no_rapid_retract`; and the operation its
//! `positions` (`predrill`, `lead_in`, `exit`: point references).
//!
//! Every one is optional and left out when unset, so older designs read as before. The last
//! release opens a design that has them with a warning about the newer format and keeps what it
//! cannot read for the next save.
