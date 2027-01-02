//! The simulation: the game world as the game server runs it, on top of tsl-world's
//! objects and tsl-walkmesh's queries. Each piece follows the server's code and is checked
//! against the game by the runtime (legacy-hook), as the crates below it are.
//!
//! So far: an area's objects as CSWSArea keeps them (one list of every object, sorted by x
//! which the object queries search, and the doors' and placeables' bounding boxes and
//! walkmeshes, which walks meet), where LoadGIT's AddToArea puts each object it loads
//! (`Area::place`: creatures where ComputeSafeLocation finds room for them, waypoints dropped
//! onto the walkmesh, everything else where the GIT says), and doors opening and closing
//! (`door`). Subareas (`subarea`): which doors, triggers, encounters and areas of effect hold
//! a point or a walk crosses, and the enter and exit events a creature's move posts; where a
//! transition trigger or door leads and how the party arrives (`transition`). Creatures' path
//! requests planned by the server's pathfinder (`path`). The action queue (`actions`):
//! the Action* functions' nodes, RunActions and the handlers (`run`), creatures walking their
//! paths (`walk`). Conversations (`dialogue`):
//! tsl-dialogue's steps over the world and the script host.

pub mod action_log;
#[cfg(test)]
mod hp_reads_tests;
#[cfg(test)]
mod test_world;
pub mod actions;
pub mod app_frame;
pub mod aoe;
pub mod ai;
pub mod ai_update;
pub mod area;
pub mod avoid;
pub mod barks;
pub mod cast;
pub mod client_combat;
pub mod client_link;
pub mod client_update;
pub mod clock;
pub mod combat;
pub mod direct_line;
pub mod dialogue;
pub mod dialogue_start;
pub mod dialogue_walk;
pub mod disturbances;
pub mod dual_companions;
pub mod phase_a;
pub mod phase_b;
pub mod phase_c;
pub mod phase_d;
pub mod citadel_orbital;
pub mod citadel_hangar_shop;
pub mod citadel_offgrid_rooms;
pub mod planetary_whispers;
pub mod resonance_cascades;
pub mod telos_ambush;
pub mod telos_tsf_dispatch;
pub mod onderon_diplomat;
pub mod ithorian_attack;
pub mod polar_vision;
pub mod torment_philosophy;
pub mod companion_cycles;
pub mod telos_palindrome;
pub mod undivided;
pub mod kreia_telepathy;
pub mod undivided_prestige;
pub mod alignment_choices;
pub mod faction_bridge;
pub mod cut_the_threads;
pub mod telos_surface_politics;
pub mod midgame_factions;
pub mod cycles_echoes;
pub mod korriban_echoes;
pub mod onderon_politics;
pub mod dantooine_politics;
pub mod early_wisint_checks;
pub mod oppose_force;
pub mod peragus_cafeteria;
pub mod create;
pub mod creature_events;
pub mod creature_ops;
pub mod creature_stats;
pub mod detect;
pub mod door;
pub mod encounters;
pub mod drive;
pub mod equip_rules;
pub mod event_handlers;
pub mod events;
pub mod fight;
pub mod heartbeat;
pub mod host;
pub mod interact;
pub mod journal;
pub mod kill_xp;
pub mod inputs;
pub mod item_cast;
pub mod items;
pub mod levelup;
pub mod lifecycle;
pub mod listen;
pub mod load;
pub mod lock;
pub mod mines;
pub mod module_change;
pub mod module_tags;
pub mod object_life;
pub mod object_ai;
pub mod move_checks;
pub mod cutscene;
pub mod movies;
pub mod vfx;
pub mod bench;
pub mod galaxy;
pub mod presentation;
pub mod swoop_bench;
pub mod workbench;
pub mod party;
pub mod pazaak;
pub mod party_world;
pub mod path;
pub mod perception;
pub mod place;
pub mod replay;
pub mod run;
pub mod save;
pub mod script;
pub mod script_ai;
pub mod script_factions;
pub mod script_journal_party;
pub mod script_misc;
pub mod script_routines;
pub mod script_state;
pub mod server;
pub mod spawn;
pub mod stealth;
pub mod subarea;
pub mod tokens;
pub mod transition;
pub mod trigger;
pub mod usage;
pub mod use_client;
pub mod use_range;
pub mod walk;

pub use area::{Area, Creature, Thing, Walkmesh};
pub use place::{Declined, walker};
pub use telos_tsf_dispatch::{GLOBAL_CIT_TSF_OPEN, GLOBAL_TSF_HAIL_DONE, is_tsf_hangar_unlocked};
