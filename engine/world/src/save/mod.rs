//! Saving: the world written out as the game writes a saved game.
//!
//! - `gff`: what a saver writes (`Out`), CResGFF's writer that lays it out as the game's file
//! and the exact reading of a stored struct for what the world carries without modelling it.
//! - `orchestration`: tsl-module's SaveGame and save steps over a `SavedGame` and
//! a save folder: what `env`'s writes and redemption save screen go through.
//!
//! maps the game's save path (CServerExoAppInternal::SaveGame and the steps
//! runs over the next frames) and says what is modelled and what is carried.

pub mod creature;
pub mod env;
pub mod erf;
pub mod game;
pub mod gff;
pub mod git;
pub mod globals;
pub mod module;
pub mod party;
pub mod objects;
pub mod orchestration;

pub use gff::{F, Out};
