//! A CAM operation's tool orientation (`tool_orientation`, see cam-tool-orientation) can give
//! its axes as numbers (`orientation`: `axes`, with `axes`: `origin`, `z` and `x` in the setup's
//! work coordinates, for 3+2 indexed machining), and a setup can keep its machine's rotary
//! axes (`kinematics`: `axes`, each `name` A, B or C, `on` table or head, `min`, `max` in
//! degrees, `reversed`). Its post settings may name how a tilted operation is written
//! (`post.work_plane`: auto, tilted_plane or rotated).
//!
//! All are optional and left out when unset, so older designs read as before. The last release
//! opens a design that has them with a warning about the newer format and keeps what it cannot
//! read for the next save, but it would make and post a tilted operation's toolpath in the setup's
//! frame: post such designs with a build that reads this format.
