//! - [`object`]: CSWSObject's fields as its constructor leaves them, the destructor's effects, the
//! position, orientation and area setters, the dirty flags, the hit points, GetDead, the damage
//! level, the damage immunities, the looping visuals and the effect list's bookkeeping
//! SetLastHostileActor, the fade times, the client object, the portrait, ReportOverflow.
//! - [`actions`]: the action node and queue: AddAction, AddActionToFront
//! AddActionNodeParameter, ClearAllActions, the queue's walkers.
//! - [`action_gff`]: LoadObjectState and SaveObjectState, the ActionList's, EffectList's and
//! ExpressionList's loaders and savers, in the game's call order and field encoding.
//! - [`game_object_array`]: CGameObjectArray, the server's object table (the ids LoadGIT and the
//! constructors hand out).
//! - [`script_types`]: CScriptLocation and CScriptTalent.
//! - [`exo_array`]: CExoArrayList's template bodies these functions call.
//! - [`standalone`]: the game's functions the crate holds whole (tools/progress.py counts them).
//!
//! legacy-hook's `objects` module shadows some of them over the game's memory (`objects_core`)
//! tsl-sim reads and writes saved action queues through [`action_gff`].

#![forbid(unsafe_code)]

pub mod action_gff;
pub mod actions;
pub mod exo_array;
pub mod game_object_array;
pub mod object;

pub use actions::{ActionNode, Value};
pub use game_object_array::GameObjectArray;
pub use object::SwsObject;
