//! The pattern is the project's core architecture: the logic over a trait, offset for
//! offset and step by step with the engine; the operating system under it is [`devices::InputOs`] (the
//! keyboard, the mouse, the pads, the clock, the cursor) and, for the IME, [`ime::Imm`]. The standalone
//! engine's winit (and gilrs) backend implements them (tsl-render's `exo_backend.rs`); the game's own
//! DirectInput calls are glue (the COM plumbing winit and gilrs replace) and are listed, with their sizes
//! in [`standalone::GLUE`].
//!
//! - [`bindings`]: the logical-control table CExoInputInternal's constructor fills.
//! - [`desc`]: the three event description classes.
//! - [`core`]: [`core::ExoInput`], the object's state and the functions that only touch it.
//! - [`get_events`]: GetEvents (devices' state to the client's events).
//! - [`devices`]: the wrapper's logic (the pad poll, the keyboard and mouse reads, SetActive).
//! - [`window`]: the window's mouse messages.
//! - [`controller`]: the pad's kind by name and GUID.
//! - [`ime`], [`keyname`]: the IME text and the key names.
//! - [`standalone`]: the functions held, for tools/progress.py.

pub mod bindings;
pub mod controller;
pub mod core;
pub mod desc;
pub mod devices;
pub mod get_events;
pub mod keyname;
pub mod window;

pub use crate::core::{EventRecord, ExoInput};
pub use crate::devices::InputOs;
