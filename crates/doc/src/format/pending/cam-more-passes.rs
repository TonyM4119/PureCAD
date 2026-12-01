//! A CAM operation's passes can keep the rest of Fusion's Passes tab (`passes.more`):
//! `min_cutting_radius`, `finishing_smoothing`, `finishing_overlap`, `lead_end_distance`,
//! `outer_corner`, `tangential_extension`, `preserve_order`, `both_ways`, `roughing_smoothing`,
//! `finishing_step_downs`, `wall_taper`, `approach`, `finish_final_only`, `no_rough_final`,
//! `uneven_step_downs`, `order_by_depth`, `no_order_by_islands`, `stock_on_islands`,
//! `order_by_step`, `thin_wall`, `axial_stock`, `smoothing` and `feed_optimization`
//! (`max_angle`, `radius`, `distance`, `feed`, `inner_only`).
//!
//! Every one is optional and left out when unset, so older designs read as before. The last
//! release opens a design that has them with a warning about the newer format and keeps what it
//! cannot read for the next save.
