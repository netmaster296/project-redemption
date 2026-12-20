//! - **AddJournalWorldEntry**: pops the index, the entry text, then the title (each a
//! failed pop -2001); the world time (GetWorldTimer, GetWorldTime(&day, &time)); with a module
//! CSWSModule::AddWorldJournalEntry(index, &text, &title, day, time) (tsl-module's
//! `add_world_journal_entry`); then each player of the server's list with a game object, while the
//! server has its message object, is sent.
//! - **AddJournalWorldEntryStrref**: pops the entry's strref, then the title's; the
//! world time; with a module; each player (player
//! strref, title, day, time).
//! - **RemoveJournalQuestEntry**: pops the plot; **no player list answers the code 1**
//! (not 0); each player whose game object's AsSWSCreature is not null:
//! CSWSCreature::GetJournal (the party's journal), (tsl-journal's `remove`).
//! - **GetJournalQuestExperience**: pops the plot; global.jrl (CResGFF "Global", 0x808
//! "JRL "): the first entry of "Categories" whose "Tag" is the plot (`operator==`, case sensitive) gives
//! its "XP" DWORD (0 when missing: TSL's file has no such field), 0 without one or without the file
//! (tsl-journal's `quest_experience`); pushed (a failed push -2000).
//! - **SetJournalQuestEntryPicture**: pops the plot, the object, the picture, "all party
//! members", then "all players" (each -2001); the local's name is Format("NW_JOURNAL_PICTURE%s", the
//! plot's text pointer). Not all players: the object's creature (GetCreatureByGameObjectID) gets
//! CSWSScriptVarTable::SetInt(name, picture, 0) on its, and with "all party members" set and its
//! faction (CSWSCreature::GetFaction) not null, each member of the faction's list (+0 the ids, +4 the
//! count; a null list is skipped) whose creature is there and is not that creature gets it too, in list
//! order. All players: no player list answers the code 1; each player's game object's AsSWSCreature gets
//! it. An empty plot is declined: the engine formats the CExoString's pointer with `%s`, and an empty one may
//! be null (MSVC's "(null)").

use super::presentation::{Done, POP_FAILED, Stack};
use super::script_routines::Handler;
use crate::vm::Value;

/// The routines.
pub mod routine {
    pub const ADD_JOURNAL_WORLD_ENTRY: u16 = 669;
    pub const ADD_JOURNAL_WORLD_ENTRY_STRREF: u16 = 670;
    pub const DELETE_JOURNAL_WORLD_ALL_ENTRIES: u16 = 672;
    pub const DELETE_JOURNAL_WORLD_ENTRY: u16 = 673;
    pub const DELETE_JOURNAL_WORLD_ENTRY_STRREF: u16 = 674;
    pub const REMOVE_JOURNAL_QUEST_ENTRY: u16 = 368;
    pub const GET_JOURNAL_QUEST_EXPERIENCE: u16 = 384;
    pub const SET_JOURNAL_QUEST_ENTRY_PICTURE: u16 = 678;
}

/// (address, size, routines, 0xfffff82f immediates, 0xfffff830 immediates, what).
pub const HANDLERS: &[Handler] = &[
    Handler { address: 0x0066_c430, size: 556, routines: &[669], pop_codes: 3, push_codes: 0, name: "AddJournalWorldEntry" },
    Handler { address: 0x0066_c660, size: 318, routines: &[670], pop_codes: 2, push_codes: 0, name: "AddJournalWorldEntryStrref" },
    Handler { address: 0x0067_0580, size: 230, routines: &[673], pop_codes: 1, push_codes: 0, name: "DeleteJournalWorldEntry" },
    Handler { address: 0x0067_0670, size: 230, routines: &[674], pop_codes: 1, push_codes: 0, name: "DeleteJournalWorldEntryStrref" },
    Handler { address: 0x0067_04b0, size: 194, routines: &[672], pop_codes: 0, push_codes: 0, name: "DeleteJournalWorldAllEntries" },
    Handler { address: 0x0068_feb0, size: 328, routines: &[368], pop_codes: 1, push_codes: 0, name: "RemoveJournalQuestEntry" },
    // The push failure's -2000 is in the handler as a stored local (the immediate count below).
    Handler { address: 0x0068_15e0, size: 660, routines: &[384], pop_codes: 1, push_codes: 1, name: "GetJournalQuestExperience" },
    Handler { address: 0x0069_1c30, size: 918, routines: &[678], pop_codes: 5, push_codes: 0, name: "SetJournalQuestEntryPicture" },
];

/// The handler for a routine.
pub fn handler_of(routine: u16) -> Option<&'static Handler> {
    HANDLERS.iter().find(|h| h.routines.contains(&routine))
}

/// The local SetJournalQuestEntryPicture writes: "NW_JOURNAL_PICTURE" and the plot.
pub const PICTURE_LOCAL: &str = "NW_JOURNAL_PICTURE";

/// RemoveJournalQuestEntry's and SetJournalQuestEntryPicture's answer without a player list.
pub const NO_PLAYER_LIST: i32 = 1;

/// One entry of the server's player list as the handlers walk it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    /// The CSWSPlayer as the messages take it (the runtime pointer, the sim's index).
    pub handle: u32,
    /// CSWSPlayer::GetGameObject is not null: its id.
    pub object: Option<u32>,
    /// Its AsSWSCreature is not null.
    pub creature: bool,
}

/// What a handler does, in the order the engine calls.
#[derive(Clone, Debug, PartialEq)]
pub enum JournalCall {
    /// CSWSModule::AddWorldJournalEntry(index, &text, &title, day, time).
    AddWorldEntry { index: i32, text: String, title: String, day: u32, time: u32 },
    /// on the server's message object.
    SendWorldEntry { player: u32, index: i32, text: String, title: String, day: u32, time: u32 },
    /// on the module.
    AddWorldEntryStrref { strref: i32, title: i32, day: u32, time: u32 },
    SendWorldEntryStrref { player: u32, strref: i32, title: i32, day: u32, time: u32 },
    /// on the module.
    RemoveWorldEntry { index: i32 },
    SendWorldEntryRemoved { player: u32, index: i32 },
    /// on the module.
    RemoveWorldEntryStrref { strref: i32 },
    SendWorldEntryStrrefRemoved { player: u32, strref: i32 },
    /// on the module.
    ClearWorldJournal,
    SendWorldJournalCleared { player: u32 },
    /// CSWSCreature::GetJournal, then on it.
    RemoveQuest { creature: u32, plot: String },
    /// CSWSScriptVarTable::SetInt(name, value, 0) on the creature's.
    SetLocalInt { creature: u32, name: String, value: i32 },
}

/// What the handlers ask of the world, each one of the game's functions.
pub trait JournalEnv {
    /// CServerExoApp::GetModule is not null.
    fn has_module(&mut self) -> bool;
    /// CServerExoApp::GetSWSMessage is not null.
    fn has_message(&mut self) -> bool;
    /// GetWorldTimer's GetWorldTime: (day, time of day).
    fn world_time(&mut self) -> (u32, u32);
    /// CServerExoApp::GetPlayerList: None for a null list, else its players in order.
    fn players(&mut self) -> Option<Vec<Player>>;
    /// global.jrl's experience for the plot (tsl-journal's `quest_experience`).
    fn quest_experience(&mut self, plot: &str) -> i32;
    /// GetCreatureByGameObjectID(id) is not null.
    fn creature(&mut self, id: u32) -> bool;
    /// CSWSCreature::GetFaction's member list (ids in order); None for no faction, Some(empty) for a
    /// null list.
    fn faction_members(&mut self, creature: u32) -> Option<Vec<u32>>;
    /// Make the call.
    fn call(&mut self, call: JournalCall);
}

/// Why a handler's lift leaves the call to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// SetJournalQuestEntryPicture's `%s` of an empty plot's text pointer (maybe null).
    EmptyPlot,
}

fn pop<T>(v: Option<T>) -> Result<T, Done> {
    v.ok_or(Done { code: POP_FAILED, push: None })
}

fn ok() -> Done {
    Done { code: 0, push: None }
}

type R = Result<Result<Done, Declined>, Done>;

/// Run the handler of `routine`: None for a routine this module does not hold; Some(Err) where the
/// lift leaves the call to the game.
pub fn run(routine: u16, _argc: i32, stack: &mut dyn Stack, env: &mut dyn JournalEnv) -> Option<Result<Done, Declined>> {
    use routine::*;
    let r = match routine {
        ADD_JOURNAL_WORLD_ENTRY => add_world_entry(stack, env),
        ADD_JOURNAL_WORLD_ENTRY_STRREF => add_world_entry_strref(stack, env),
        DELETE_JOURNAL_WORLD_ENTRY => delete_world_entry(stack, env, false),
        DELETE_JOURNAL_WORLD_ENTRY_STRREF => delete_world_entry(stack, env, true),
        DELETE_JOURNAL_WORLD_ALL_ENTRIES => delete_all(env),
        REMOVE_JOURNAL_QUEST_ENTRY => remove_quest(stack, env),
        GET_JOURNAL_QUEST_EXPERIENCE => quest_experience(stack, env),
        SET_JOURNAL_QUEST_ENTRY_PICTURE => quest_picture(stack, env),
        _ => return None,
    };
    Some(match r {
        Ok(Ok(d)) | Err(d) => Ok(d),
        Ok(Err(why)) => Err(why),
    })
}

/// The players with a game object, as each handler's loop takes them (the message object is asked
/// once, before the loop; a player without a game object is skipped).
fn messaged(env: &mut dyn JournalEnv, message: bool) -> Vec<u32> {
    let Some(players) = env.players() else { return Vec::new() };
    players.iter().filter(|p| p.object.is_some() && message).map(|p| p.handle).collect()
}

fn add_world_entry(stack: &mut dyn Stack, env: &mut dyn JournalEnv) -> R {
    // GetSWSMessage and GetModule are asked before the pops.
    let message = env.has_message();
    let module = env.has_module();
    let index = pop(stack.int())?;
    let text = pop(stack.string())?;
    let title = pop(stack.string())?;
    let (day, time) = env.world_time();
    if module {
        env.call(JournalCall::AddWorldEntry { index, text: text.clone(), title: title.clone(), day, time });
    }
    for player in messaged(env, message) {
        env.call(JournalCall::SendWorldEntry { player, index, text: text.clone(), title: title.clone(), day, time });
    }
    Ok(Ok(ok()))
}

fn add_world_entry_strref(stack: &mut dyn Stack, env: &mut dyn JournalEnv) -> R {
    let message = env.has_message();
    let module = env.has_module();
    let strref = pop(stack.int())?;
    let title = pop(stack.int())?;
    let (day, time) = env.world_time();
    if module {
        env.call(JournalCall::AddWorldEntryStrref { strref, title, day, time });
    }
    for player in messaged(env, message) {
        env.call(JournalCall::SendWorldEntryStrref { player, strref, title, day, time });
    }
    Ok(Ok(ok()))
}

fn delete_world_entry(stack: &mut dyn Stack, env: &mut dyn JournalEnv, strref: bool) -> R {
    let message = env.has_message();
    let module = env.has_module();
    let n = pop(stack.int())?;
    if module {
        env.call(if strref { JournalCall::RemoveWorldEntryStrref { strref: n } } else { JournalCall::RemoveWorldEntry { index: n } });
    }
    for player in messaged(env, message) {
        env.call(if strref { JournalCall::SendWorldEntryStrrefRemoved { player, strref: n } } else { JournalCall::SendWorldEntryRemoved { player, index: n } });
    }
    Ok(Ok(ok()))
}

fn delete_all(env: &mut dyn JournalEnv) -> R {
    let message = env.has_message();
    if env.has_module() {
        env.call(JournalCall::ClearWorldJournal);
    }
    for player in messaged(env, message) {
        env.call(JournalCall::SendWorldJournalCleared { player });
    }
    Ok(Ok(ok()))
}

fn remove_quest(stack: &mut dyn Stack, env: &mut dyn JournalEnv) -> R {
    let plot = pop(stack.string())?;
    let Some(players) = env.players() else { return Ok(Ok(Done { code: NO_PLAYER_LIST, push: None })) };
    for p in players {
        if let Some(creature) = p.object.filter(|_| p.creature) {
            env.call(JournalCall::RemoveQuest { creature, plot: plot.clone() });
        }
    }
    Ok(Ok(ok()))
}

fn quest_experience(stack: &mut dyn Stack, env: &mut dyn JournalEnv) -> R {
    let plot = pop(stack.string())?;
    let xp = env.quest_experience(&plot);
    Ok(Ok(Done { code: 0, push: Some(Value::Int(xp)) }))
}

fn quest_picture(stack: &mut dyn Stack, env: &mut dyn JournalEnv) -> R {
    let plot = pop(stack.string())?;
    let object = pop(stack.object())?;
    let picture = pop(stack.int())?;
    let all_party = pop(stack.int())?;
    let all_players = pop(stack.int())?;
    if plot.is_empty() {
        return Ok(Err(Declined::EmptyPlot));
    }
    let name = format!("{PICTURE_LOCAL}{plot}");
    let set = |env: &mut dyn JournalEnv, creature: u32| env.call(JournalCall::SetLocalInt { creature, name: name.clone(), value: picture });
    if all_players == 0 {
        if env.creature(object) {
            set(env, object);
            if all_party != 0
                && let Some(members) = env.faction_members(object)
            {
                for member in members {
                    if member != object && env.creature(member) {
                        set(env, member);
                    }
                }
            }
        }
    } else {
        let Some(players) = env.players() else { return Ok(Ok(Done { code: NO_PLAYER_LIST, push: None })) };
        for p in players {
            if let Some(creature) = p.object.filter(|_| p.creature) {
                set(env, creature);
            }
        }
    }
    Ok(Ok(ok()))
}

#[cfg(test)]
mod tests;
