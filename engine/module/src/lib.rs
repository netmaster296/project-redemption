//! - `resources`: which resource tables a module brings (CSWSModule::AddModuleResources and the
//! resource loader thread's job, RemoveModuleResources, the language folders' modules folders)
//! `resman` runs them over tsl-resman's `ResMan`.
//! - `module`: CSWSModule's constructor; `area`: CSWSArea's (and CSWArea's) constructor and the
//! module load's per-area step; `layout`: the vocabulary they state their objects in.
//! - `unload`: CServerExoAppInternal::UnloadModule.
//! - `triggers`: CSWSArea::LoadTriggers.
//! - `save`: the module's side of a save (the archive's open and close
//! SaveModuleInProgress, IncludeModuleInSave).
//! - `area_runtime`: CSWSArea at run time (the object list, AIUpdate and the weather, the
//! visual effects, the load's own steps, the list savers, the destructor).
//! - `module_runtime`: CSWSModule at run time (its update and time of day, the area cache, the
//! limbo creatures, a path request's routing, the tag table, the world journal).
//! - `save_game`: the server's save and load entry points, the
//! autosave's disk test, the module change's save choices (AutoSaveOnEnteringModule
//! DoModuleEnterSaveCleanup), where a module comes from, UpdateMapData, the
//! areas' exits before a module change and the move's time; `save_steps`: the steps a save
//! runs, the transition autosave (DoPCAutosave), savenfo.res's fields, the
//! autosave params and the status summary, and the module's own savers the steps reach.
//!
//! legacy-hook implements the traits over the game's memory and hooks the engine (module =
//! shadow, then replace); tsl-sim and tsl-world implement them over their own server.
//! has each function, its address and what checks it.

pub mod area;
pub mod area_runtime;
pub mod layout;
pub mod lists;
pub mod load;
pub mod module;
pub mod module_runtime;
pub mod pathpoints;
pub mod resman;
pub mod resources;
pub mod save;
pub mod save_game;
pub mod save_steps;
pub mod teardown;
pub mod triggers;
pub mod unload;
