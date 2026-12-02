//! A CAM operation's linking can keep a `stay_down_distance` (mm), Fusion's Maximum Stay-Down
//! Distance: with Keep Tool Down, the tool stays down only when the way back to the next pass is
//! no longer than it.
//!
//! It is optional and left out when unset (50.8 mm, 2 in), so older designs read as before. The
//! last release opens a design that has it with a warning about the newer format and keeps what
//! it cannot read for the next save.
