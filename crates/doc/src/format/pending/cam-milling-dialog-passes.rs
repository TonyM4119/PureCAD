//! A CAM operation's `passes.more` can keep more of Fusion's Passes tab: a face's
//! `pass_direction` (degrees), `pass_extension` and `stock_offset` (mm); a 2D adaptive's
//! `slot_clearing` width (mm) and `order_by_area`; a pocket's `morphed_spiral` and
//! `stepover_cusps`; and `leads_all_finishing`.
//!
//! Every one is optional and left out when unset, so older designs read as before. The last
//! release opens a design that has them with a warning about the newer format and keeps what it
//! cannot read for the next save.
