//! - [`broadcast`]: the CC-message broadcasts (the faction's players around
//! the creature's own player, the area's players) and (the spell's witnesses)
//! - [`gold`]: AddGold, the gold lost, the components' and chemicals' counters and their feedback
//! TransferGold, SendFeedbackMessage
//!
//! The messages are tsl-net's writers: a CC message is SendServerToPlayerCCMessage(player, kind
//! data, 0) (tsl-net's cc::build(kind, data)), the voice chat
//! `SendServerToPlayerVoiceChat_Play`; the traits hand the
//! implementor the kind and the data, which tsl-sim turns into the frames.

pub mod area;
pub mod gold;

pub use tsl_combat::{Message, NewEffect};

/// A call the implementation can't answer as the game would (memory it can't read, a model it
/// doesn't have): the lift stops there and the caller leaves the function to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left(pub &'static str);

pub type Answer<T> = Result<T, Left>;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// An effect of the creature's list as these functions read
/// it: its id (+0, +4), type (+8), subtype, creator and GetInteger(0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectView {
    pub id: u64,
    pub kind: u16,
    pub subtype: u16,
    pub creator: u32,
    pub int0: i32,
}

/// Vector::operator-=(out, a, b): `a - b` per component, each stored as a float.
pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn within_30m(a: [f32; 3], b: [f32; 3]) -> bool {
    let d = sub(a, b);
    let squared = crate::object::dot(d, d);
    let limit = (30.0f32 as f64 * 30.0f32 as f64) as f32;
    squared <= limit
}
