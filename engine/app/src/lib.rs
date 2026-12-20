//! - `forwarders`: CServerExoApp's members, nearly all one line over the internal object, as a
//! table checked against the game's code, and the few that do more.
//! - `internal`: CServerExoAppInternal's fields, its constructor and destructor, the typed object
//! lookups (GetCreatureByGameObjectID and its siblings), GetModule, the client object lookups
//! CObjectTableManager.
//! - `mainloop`: CServerExoAppInternal::MainLoop, the server's frame, step by step
//! with the game's branch conditions, and the module start around it (StartNewModule
//! ExecuteLoadModule, LoadCharacterStart, DealWithLoadGameError, Shutdown).
//! - `services`: StartServices and StopServices (what the server makes and takes down), the
//! server info from the ini, DumpServerOptionsToLog.
//! - `players`: PlayerListChange, GetPlayerListString, InitiateModuleForPlayer
//! MovePlayerToArea, the server status to the players, GetFactionOfObject, the player lookups.
//! - `pause`: the pause flags, SetPauseState and the three world timers, the exclusion lists
//! GetActiveTimer, the shutdown timer and the two frame timers.
//! - `bridges`: the server's small bridges into the module's area, the walkmesh and the client app
//! (the camera keep-out's and the surface normal's forwarders, the dialogue's client thunks) and
//! the helpers beside them.
//! - `standalone`: the table tools/progress.py counts.
//!
//! legacy-hook shadows the leaf functions against the game (`server_core = off|shadow`; the main
//! loop and the services own the game's lifetime and stay the game's), tsl-sim takes its frame
//! order from `mainloop`. is the map.

#![forbid(unsafe_code)]

pub mod forwarders;
pub mod mainloop;
pub mod module_start;
pub mod pause;
/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
