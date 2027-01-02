//! KOTOR II's creature AI as the engine runs it, without the game.
//!
//! - `target`: the AI's target search, which the combat round asks for a new
//! target when its own is gone, and CSWSObject::GetAIStateReputation.
//! - `talent`: the talent choice behind GetCreatureTalentBest / GetCreatureTalentRandom
//! and HasTalent, over tsl-rules' `World`.
//!
//! legacy-hook implements the traits over the game's memory (its `ai` module, shadow), and
//! tsl-world over its creatures with what the simulation supplies (`ai_view.rs`). `Answer<T>`
//! is `Err(Left)` where an implementation can't be sure of an answer; the caller then leaves
//! the call to whoever can answer it (the game, in the runtime).

pub mod jedi_support;
pub mod state;
pub mod talent;
pub mod target;

pub use tsl_rules::{Answer, Left};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
