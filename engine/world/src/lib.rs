//! The game world without the game: the server's area objects as the game holds them
//! loaded from GFF structs (templates and GITs, saved or not) the way its loaders load them.
//!
//! Each object kind is a plain struct with the fields the game's object has, named after the
//! GFF labels they come from, and a loader that follows the game's: the order of its reads, the
//! defaults it passes (often the field's own value, so what a constructor set matters), how it
//! rounds floats and lowercases text, and its quirks. Loaders read through `gff::Reader`, the
//! game's own GFF reading API; `gff::File` answers it from a file's bytes, and the runtime
//! (legacy-hook) answers it from the live CResGFF the game's loader was handed, then compares
//! what the loader here produced with what the game's loader left in the object's memory. That
//! is how every loader here is verified, as tsl-walkmesh's queries are.
//!
//! Floats are kept as their bits (`[u32; 3]` for a vector): the game copies them through x87
//! loads and stores, and comparing bits is the only way to tell whether a value is exactly the
//! game's.

pub mod ai_view;
pub mod aoe;
pub mod area;
pub mod area_objects_life;
pub mod breakable;
pub mod c2da;
pub mod chargen;
pub mod client_stats;
pub mod cast_view;
pub mod combat_view;
pub mod creature;
pub mod creature_ops;
pub mod creature_load;
pub mod creature_template;
pub mod creature_template_world;
pub mod crt;
pub mod creature_follow;
pub mod creature_new;
pub mod door;
pub mod effects;
pub mod faction;
pub mod factions;
pub mod encounter;
pub mod gff;
pub mod git;
pub mod heads_view;
pub mod ids;
pub mod item;
pub mod item_cast_view;
pub mod levelup_view;
pub mod loc;
pub mod object;
pub mod object_life;
pub mod path_points;
pub mod placeable;
pub mod properties;
pub mod round;
pub mod rules;
pub mod rules_load;
pub mod rules_view;
pub mod save;
pub mod script_vars;
pub mod state_view;
pub mod sound;
pub mod spawn_view;
pub mod stats;
pub mod stats_accessors;
pub mod store;
pub mod tables;
pub mod talk;
pub mod trigger;
pub mod waypoint;

pub use aoe::AreaOfEffect;
pub use area::Area;
pub use creature::Creature;
pub use door::Door;
pub use encounter::Encounter;
pub use git::{Git, Resources};
pub use ids::ObjectIds;
pub use item::Item;
pub use loc::{Loc, NoTalk, Talk};
pub use object::{INVALID, Object, ObjectId};
pub use placeable::Placeable;
pub use rules::{NoRules, Rules, Table, TableSet};
pub use sound::Sound;
pub use store::Store;
pub use trigger::Trigger;
pub use waypoint::Waypoint;
