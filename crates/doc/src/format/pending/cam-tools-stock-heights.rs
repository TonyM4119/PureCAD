//! A design's `cam` can keep a tool library (`tools`: numbered tools with a name, shape, size,
//! speed and feeds). A setup can keep the stock's shape (`stock.mode`: a fixed box, a cylinder, a
//! tube or another body, with `size`, `diameter`, `inner_diameter`, `height` and `body`), its
//! work axes (`orientation`), and what its origin is on (`origin_on`: the model's box or a
//! picked `origin_point`), with nine origin points on the box's top and nine on its bottom. An
//! operation can keep its own `heights` (clearance, retract, top and bottom, each measured from
//! the stock, the model, its sketch or the origin) and its tool's `name`.
//!
//! An older design is not rewritten: without these it has the relative stock box, the model's
//! axes, the origin on the stock, the setup's heights and no library, as before. The last
//! release opens a design that has them with a warning about the newer format and keeps what it
//! cannot read for the next save.
