//! A CAM contour, pocket or adaptive operation can keep outlines picked on the model besides a
//! sketch's profiles (`geometry.chains`, and `geometry.sketch` left out when there is none):
//! each chain's `chain` is `face_contours` (`faces`, `same_plane`, `loops`, `side`), `chain`
//! (`edges`, `open`, `reverse`, an open chain's `extension`, `start_extension` and
//! `end_extension`) or `silhouette` (`bodies`, `tolerance`, `loops`, `side`), with an optional
//! `name`.
//!
//! Every one is optional and left out when unset, so older designs read as before. The last
//! release opens a design that has them with a warning about the newer format and keeps what it
//! cannot read for the next save; an operation whose sketch is left out does not load there.
