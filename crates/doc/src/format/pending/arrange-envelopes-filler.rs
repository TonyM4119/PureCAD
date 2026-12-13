//! An Arrange can pack onto envelopes (`envelopes`: flat faces or closed sketch profiles, in place
//! of sheets of a set size on a plane), a part can be a filler (`filler` on an item: as many more
//! of it as fit fill the room the others leave), and the parts can be packed by their true
//! outlines (`solver: true_shape`, with `part_in_part: false` keeping parts out of each other's
//! holes) or stacked in a volume (`solver: 3d` by their boxes, with `tip` laying them on their
//! sides, or `solver: true_shape3d` by their outlines, with the volume's `height`).
//! A design can also hold `kind: arrange_components`: placements of components arranged as one
//! (`paths`, with the same settings), worked out again whenever the design is evaluated.
//!
//! Older designs have none of these and read as before. The last release opens a design that uses
//! them with a warning about the newer format, and keeps what it cannot read for the next save.
