//! KOTOR II's GUI framework rewritten in Rust: panels and
//! controls built from.gui layouts, their layout and scaling to the screen (with Aspyr's
//! widescreen anchoring), hit-testing, the controls' own logic (scroll bars, sliders, progress
//! bars, list boxes), the manager's panel list and modal stack. has the map.

// The game's x87 compares treat NaN their own way; the code says exactly which. And the code
// keeps the game's own order of operations and assignments (`top = height - fill + top`).
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::assign_op_pattern, clippy::needless_late_init, clippy::manual_range_contains)]

pub mod action_queue;
pub mod addr;
pub mod drawworld;
pub mod fpu;
pub mod funcs;
pub mod gl;
pub mod mem;
pub mod obj;
pub mod overlay;
pub mod rect;
pub mod snapshot;
pub mod vtables;
pub mod world;

pub use overlay::{Overlay, Models};
pub use rect::Extent;
pub use world::{Conv, Mem, Res, Stop, World};
