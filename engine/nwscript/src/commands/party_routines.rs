//! - **AddToParty**: pops the joining object, then the leader; both creatures
//! (GetCreatureByGameObjectID, the leader's first) with set: the leader's faction
//! (CSWSCreature::GetFaction) not null takes the joining id (CSWSFaction::AddMember(id, 0)).
//! - **RemoveFromParty**: pops the object; a creature with set and a faction:
//! on it (tsl-world faction.rs `remove_member`).
//! - **AddPartyMember**: pops the NPC number, then the creature; (npc
//! creature) on the party table; when it answers non-zero the client's creature for the id
//! (ServerToClientObjectId, the client's GetCreatureByGameObjectID) and the server's are looked up
//! then CSWCCreature::SetInParty(1) on the client's and CSWSCreature::SetInParty(1, 1) on the server's.
//! Pushes the answer.
//! - **RemovePartyMember**: pops the NPC number; GetNPCObject(npc, 0, 1) (no creation)
//! then; when it answers non-zero SetInParty(0) on the client's and (0, 1) on the
//! server's creature for that id. Pushes the answer.
//! - **RemoveNPCFromPartyToBase**: RemovePartyMember's steps, then
//! whatever they answered; pushes answer.
//! - **GetPUPOwner**: pops the object; (its puppet number), then
//! (the owner's creature): its id, else OBJECT_INVALID.
//! - **ShowPartySelectionGUI**: pops the exit script, then with argc above 2 the two
//! forced NPCs (default -1), with argc above 3 "allow cancel" (default 0); (&script, 1
//! npc1, npc2, cancel) on the client's in-game GUI.
//! - **SetFormation**: pops the anchor, the creature, the pattern and the position; the
//! creature's CSWSCreature::SetFormation(anchor, pattern, position) (tsl-party formation.rs).
//! - **SetCurrentForm**: pops the creature, then the form; GetGameObject's object with an
//! AsSWSCreature whose stats know the form as a spell (HasSpell): =
//! form.

use super::INVALID;
use super::presentation::{Done, POP_FAILED, Stack};
use super::script_routines::Handler;
use crate::vm::Value;

/// The routines.
pub mod routine {
    pub const ADD_TO_PARTY: u16 = 572;
    pub const REMOVE_FROM_PARTY: u16 = 573;
    pub const ADD_PARTY_MEMBER: u16 = 574;
    pub const REMOVE_PARTY_MEMBER: u16 = 575;
    pub const REMOVE_NPC_FROM_PARTY_TO_BASE: u16 = 846;
    pub const SPAWN_AVAILABLE_NPC: u16 = 698;
    pub const SPAWN_AVAILABLE_PUP: u16 = 839;
    pub const ADD_PARTY_PUPPET: u16 = 840;
    pub const GET_PUP_OWNER: u16 = 841;
    pub const SWITCH_PLAYER_CHARACTER: u16 = 11;
    pub const SET_PARTY_LEADER: u16 = 13;
    pub const SHOW_PARTY_SELECTION_GUI: u16 = 712;
    pub const REBUILD_PARTY_TABLE: u16 = 876;
    pub const SET_FORMATION: u16 = 729;
    pub const SET_CURRENT_FORM: u16 = 859;
}

pub const HANDLERS: &[Handler] = &[
    Handler { address: 0x0066_ca80, size: 208, routines: &[572], pop_codes: 2, push_codes: 0, name: "AddToParty" },
    Handler { address: 0x0068_fd40, size: 123, routines: &[573], pop_codes: 1, push_codes: 0, name: "RemoveFromParty" },
    Handler { address: 0x0066_c990, size: 236, routines: &[574], pop_codes: 2, push_codes: 1, name: "AddPartyMember" },
    Handler { address: 0x0069_0000, size: 227, routines: &[575], pop_codes: 1, push_codes: 1, name: "RemovePartyMember" },
    Handler { address: 0x0069_b840, size: 244, routines: &[846], pop_codes: 1, push_codes: 1, name: "RemoveNPCFromPartyToBase" },
    Handler { address: 0x0069_3620, size: 229, routines: &[698], pop_codes: 2, push_codes: 1, name: "SpawnAvailableNPC" },
    Handler { address: 0x0069_b350, size: 229, routines: &[839], pop_codes: 2, push_codes: 1, name: "SpawnAvailablePUP" },
    Handler { address: 0x0069_b440, size: 237, routines: &[840], pop_codes: 2, push_codes: 1, name: "AddPartyPuppet" },
    Handler { address: 0x0069_b530, size: 166, routines: &[841], pop_codes: 1, push_codes: 1, name: "GetPUPOwner" },
    Handler { address: 0x0069_4400, size: 103, routines: &[11], pop_codes: 1, push_codes: 1, name: "SwitchPlayerCharacter" },
    Handler { address: 0x0069_6250, size: 714, routines: &[13], pop_codes: 1, push_codes: 1, name: "SetPartyLeader" },
    Handler { address: 0x0069_2ce0, size: 365, routines: &[712], pop_codes: 4, push_codes: 0, name: "ShowPartySelectionGUI" },
    Handler { address: 0x0069_c460, size: 1328, routines: &[876], pop_codes: 0, push_codes: 0, name: "RebuildPartyTable" },
    Handler { address: 0x0069_6cc0, size: 191, routines: &[729], pop_codes: 4, push_codes: 0, name: "SetFormation" },
    Handler { address: 0x0069_1020, size: 188, routines: &[859], pop_codes: 2, push_codes: 0, name: "SetCurrentForm" },
];

/// The handler for a routine.
pub fn handler_of(routine: u16) -> Option<&'static Handler> {
    HANDLERS.iter().find(|h| h.routines.contains(&routine))
}

/// RebuildPartyTable's tags by NPC number, and where the engine keeps each (.rdata).
pub const NPC_TAGS: [(&str, u32); 12] = [
    ("atton", 0x0099_516c),
    ("baodur", 0x0099_5164),
    ("mand", 0x0099_515c),
    ("g0t0", 0x0099_5154),
    ("handmaiden", 0x0099_5148),
    ("hk47", 0x0099_5140),
    ("kreia", 0x0099_5188),
    ("mira", 0x0099_5138),
    ("t3m4", 0x0099_5130),
    ("visasmarr", 0x0099_5124),
    ("hanharr", 0x0099_511c),
    ("disciple", 0x0099_5110),
];
/// RebuildPartyTable's puppet 0 tag.
pub const PUPPET_TAG: (&str, u32) = ("remote", 0x0099_58e0);

pub const CREATURE_CONTROLLED: usize = 0x10e8;
pub const CREATURE_PARTY_MEMBER: usize = 0x11ac;
pub const CREATURE_RESURRECTED: usize = 0xf4;
pub const CREATURE_FORM: usize = 0x1110;
/// SetPartyLeader's effect: its type and duration bits.
pub const RESURRECTION_EFFECT: u16 = 4;
pub const RESURRECTION_DURATION: u16 = 0;
/// SetPartyLeader(-1)'s slot for CSWParty::SetLeader.
pub const LEADER_PLAYER: i32 = -3;

/// What a handler does, in the order the engine calls. The ones the party table answers return it
/// through [`PartyEnv::call`] (0 for the others).
#[derive(Clone, Debug, PartialEq)]
pub enum PartyCall {
    /// CSWSCreature::GetFaction of `leader`'s creature, then CSWSFaction::AddMember(member, 0).
    JoinFaction { leader: u32, member: u32 },
    /// CSWSCreature::GetFaction of the creature, then on it.
    LeaveFaction { creature: u32 },
    /// : answers non-zero when the NPC joined.
    AddNpc { npc: i32, creature: u32 },
    /// : answers non-zero when it left.
    RemoveNpc { npc: i32 },
    /// : the NPC's creature removed; its answer.
    RemoveNpcCreature { npc: i32 },
    /// : the creature's id.
    SpawnNpc { npc: i32, location: u32 },
    /// : the creature's id.
    SpawnPuppet { puppet: i32, location: u32 },
    /// : answers non-zero when it joined.
    AddPuppet { puppet: i32, creature: u32 },
    /// : 1 or 0.
    Switch { npc: i32 },
    /// CSWCCreature::SetInParty(on) on the client's creature for this server id.
    ClientInParty { creature: u32, on: bool },
    /// CSWSCreature::SetInParty(on, 1).
    InParty { creature: u32, on: bool },
    /// The client's creature for this server id: = 1.
    ClientPuppet { creature: u32 },
    /// on the server's creature.
    Puppet { creature: u32 },
    /// A CGameEffect(1) of type 4, duration bits 0, CSWSObject::ApplyEffect(e, 0, 0) on the creature.
    Resurrect { creature: u32 },
    /// The creature's = 1.
    Resurrected { creature: u32 },
    /// CSWParty::SetLeader(slot).
    SetLeader { slot: i32 },
    /// on the client's in-game GUI.
    PartySelection { script: String, npc1: i32, npc2: i32, cancel: i32 },
    SetNpcObject { npc: i32, id: u32 },
    SetPuppetObject { puppet: i32, id: u32 },
    /// CSWSCreature::SetFormation(anchor, pattern, position).
    SetFormation { creature: u32, anchor: u32, pattern: i32, position: i32 },
    /// The creature's = form.
    SetForm { creature: u32, form: i32 },
}

/// What the handlers ask of the world, each one of the game's functions or a field.
pub trait PartyEnv {
    /// GetCreatureByGameObjectID(id) is not null (GetGameObject and AsSWSCreature for SetCurrentForm).
    fn creature(&mut self, id: u32) -> bool;
    /// A creature's dword (CREATURE_CONTROLLED, CREATURE_PARTY_MEMBER).
    fn creature_dword(&mut self, creature: u32, offset: usize) -> u32;
    /// CSWSCreature::GetFaction is not null.
    fn has_faction(&mut self, creature: u32) -> bool;
    /// The client's creature for this server id is there (ServerToClientObjectId, then the client's
    /// GetCreatureByGameObjectID).
    fn client_creature(&mut self, id: u32) -> bool;
    /// CSWPartyTable::GetNPCObject(npc, 0, 1): the NPC's creature id without making one.
    fn npc_object(&mut self, npc: i32) -> u32;
    /// : the creature's puppet number.
    fn puppet_number(&mut self, id: u32) -> i32;
    /// : its owner's creature id (+4), None for none.
    fn puppet_owner(&mut self, puppet: i32) -> Option<u32>;
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn client_id(&mut self, id: u32) -> u32;
    /// CSWParty's slots: the client ids of its count's slots, in order.
    fn client_slots(&mut self) -> Vec<u32>;
    /// The client's creature for this client id and its GetServerCreature: the server creature's id.
    fn server_creature_of_client(&mut self, client_id: u32) -> Option<u32>;
    /// The creature's virtual 0x94 answers 1.
    fn dead(&mut self, creature: u32) -> bool;
    /// The creature's virtual GetCurrentHitPoints(0) (0x9c), a short.
    fn current_hit_points(&mut self, creature: u32) -> i16;
    /// GetPartyTable and GetModule are both not null (RebuildPartyTable's two tests).
    fn table_and_module(&mut self) -> bool;
    /// on the module: the first object with the tag, OBJECT_INVALID for none.
    fn object_by_tag(&mut self, tag: &str) -> u32;
    /// CSWPartyTable::GetIsNPCAvailable(npc).
    fn npc_available(&mut self, npc: i32) -> bool;
    /// : the puppet is available.
    fn puppet_available(&mut self, puppet: i32) -> bool;
    /// on the creature's stats: a class of it knows the spell.
    fn has_spell(&mut self, creature: u32, spell: i32) -> bool;
    /// Make the call; the party table's answer for the calls that have one.
    fn call(&mut self, call: PartyCall) -> u32;
}

fn pop<T>(v: Option<T>) -> Result<T, Done> {
    v.ok_or(Done { code: POP_FAILED, push: None })
}

fn ok() -> Done {
    Done { code: 0, push: None }
}

fn int(v: i32) -> Done {
    Done { code: 0, push: Some(Value::Int(v)) }
}

fn object(v: u32) -> Done {
    Done { code: 0, push: Some(Value::Object(v)) }
}

/// Run the handler of `routine` with `argc` arguments: None for a routine this module does not hold.
pub fn run(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> Option<Done> {
    use routine::*;
    let r = match routine {
        ADD_TO_PARTY => add_to_party(stack, env),
        REMOVE_FROM_PARTY => remove_from_party(stack, env),
        ADD_PARTY_MEMBER => add_member(stack, env),
        REMOVE_PARTY_MEMBER => remove_member(stack, env, false),
        REMOVE_NPC_FROM_PARTY_TO_BASE => remove_member(stack, env, true),
        SPAWN_AVAILABLE_NPC => spawn(stack, env, false),
        SPAWN_AVAILABLE_PUP => spawn(stack, env, true),
        ADD_PARTY_PUPPET => add_puppet(stack, env),
        GET_PUP_OWNER => puppet_owner(stack, env),
        SWITCH_PLAYER_CHARACTER => switch(stack, env),
        SET_PARTY_LEADER => set_leader(stack, env),
        SHOW_PARTY_SELECTION_GUI => party_selection(argc, stack, env),
        REBUILD_PARTY_TABLE => Ok(rebuild(env)),
        SET_FORMATION => set_formation(stack, env),
        SET_CURRENT_FORM => set_form(stack, env),
        _ => return None,
    };
    Some(r.unwrap_or_else(|d| d))
}

type R = Result<Done, Done>;

fn add_to_party(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let member = pop(stack.object())?;
    let leader = pop(stack.object())?;
    let l = env.creature(leader);
    let m = env.creature(member);
    if l && env.creature_dword(leader, CREATURE_CONTROLLED) != 0 && m && env.creature_dword(member, CREATURE_CONTROLLED) != 0 && env.has_faction(leader) {
        env.call(PartyCall::JoinFaction { leader, member });
    }
    Ok(ok())
}

fn remove_from_party(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let id = pop(stack.object())?;
    if env.creature(id) && env.creature_dword(id, CREATURE_CONTROLLED) != 0 && env.has_faction(id) {
        env.call(PartyCall::LeaveFaction { creature: id });
    }
    Ok(ok())
}

/// The client's and the server's creature for `id` looked up (in that order), then SetInParty on each
/// that is there, the client's first.
fn in_party(env: &mut dyn PartyEnv, id: u32, on: bool) {
    let client = env.client_creature(id);
    let server = env.creature(id);
    if client {
        env.call(PartyCall::ClientInParty { creature: id, on });
    }
    if server {
        env.call(PartyCall::InParty { creature: id, on });
    }
}

fn add_member(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let npc = pop(stack.int())?;
    let creature = pop(stack.object())?;
    let joined = env.call(PartyCall::AddNpc { npc, creature });
    if joined != 0 {
        in_party(env, creature, true);
    }
    Ok(int(joined as i32))
}

fn remove_member(stack: &mut dyn Stack, env: &mut dyn PartyEnv, to_base: bool) -> R {
    let npc = pop(stack.int())?;
    let id = env.npc_object(npc);
    let left = env.call(PartyCall::RemoveNpc { npc });
    if left != 0 {
        in_party(env, id, false);
    }
    if to_base {
        return Ok(int(env.call(PartyCall::RemoveNpcCreature { npc }) as i32));
    }
    Ok(int(left as i32))
}

fn spawn(stack: &mut dyn Stack, env: &mut dyn PartyEnv, puppet: bool) -> R {
    let n = pop(stack.int())?;
    let location = pop(stack.engine(2))?;
    let id = env.call(if puppet { PartyCall::SpawnPuppet { puppet: n, location } } else { PartyCall::SpawnNpc { npc: n, location } });
    Ok(object(id))
}

fn add_puppet(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let puppet = pop(stack.int())?;
    let creature = pop(stack.object())?;
    let joined = env.call(PartyCall::AddPuppet { puppet, creature });
    if joined != 0 {
        let client = env.client_creature(creature);
        let server = env.creature(creature);
        if client {
            env.call(PartyCall::ClientPuppet { creature });
        }
        if server {
            env.call(PartyCall::Puppet { creature });
        }
    }
    Ok(int(joined as i32))
}

fn puppet_owner(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let id = pop(stack.object())?;
    let puppet = env.puppet_number(id);
    Ok(object(env.puppet_owner(puppet).unwrap_or(INVALID)))
}

fn switch(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let npc = pop(stack.int())?;
    Ok(int(env.call(PartyCall::Switch { npc }) as i32))
}

fn set_leader(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let npc = pop(stack.int())?;
    let slots = env.client_slots();
    if npc == -1 {
        for client in slots {
            let Some(c) = env.server_creature_of_client(client) else { continue };
            if env.creature_dword(c, CREATURE_PARTY_MEMBER) != 1 || env.creature_dword(c, CREATURE_CONTROLLED) != 1 {
                continue;
            }
            // The virtual 0x94 first; the hit points only when it doesn't answer 1 (and the party
            // flag, tested again, is set).
            let down = env.dead(c) || (env.creature_dword(c, CREATURE_PARTY_MEMBER) != 0 && env.current_hit_points(c) < 1);
            if down {
                env.call(PartyCall::Resurrect { creature: c });
                env.call(PartyCall::Resurrected { creature: c });
            }
        }
        env.call(PartyCall::SetLeader { slot: LEADER_PLAYER });
        return Ok(int(1));
    }
    let id = env.npc_object(npc);
    let client = env.client_id(id);
    let found = slots.iter().position(|&s| s == client);
    if let Some(slot) = found {
        env.call(PartyCall::SetLeader { slot: slot as i32 });
    }
    Ok(int(found.is_some() as i32))
}

fn party_selection(argc: i32, stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let script = if argc > 0 { pop(stack.string())? } else { String::new() };
    let (mut npc1, mut npc2, mut cancel) = (-1, -1, 0);
    if argc > 1 {
        npc1 = pop(stack.int())?;
    }
    if argc > 2 {
        npc2 = pop(stack.int())?;
    }
    if argc > 3 {
        cancel = pop(stack.int())?;
    }
    env.call(PartyCall::PartySelection { script, npc1, npc2, cancel });
    Ok(ok())
}

fn rebuild(env: &mut dyn PartyEnv) -> Done {
    if !env.table_and_module() {
        return ok();
    }
    for (npc, (tag, _)) in NPC_TAGS.iter().enumerate() {
        let id = env.object_by_tag(tag);
        if id != INVALID && env.npc_available(npc as i32) {
            env.call(PartyCall::SetNpcObject { npc: npc as i32, id });
        }
    }
    let id = env.object_by_tag(PUPPET_TAG.0);
    if id != INVALID && env.puppet_available(0) {
        env.call(PartyCall::SetPuppetObject { puppet: 0, id });
    }
    ok()
}

fn set_formation(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let anchor = pop(stack.object())?;
    let creature = pop(stack.object())?;
    let pattern = pop(stack.int())?;
    let position = pop(stack.int())?;
    if env.creature(creature) {
        env.call(PartyCall::SetFormation { creature, anchor, pattern, position });
    }
    Ok(ok())
}

fn set_form(stack: &mut dyn Stack, env: &mut dyn PartyEnv) -> R {
    let creature = pop(stack.object())?;
    let form = pop(stack.int())?;
    if env.creature(creature) && env.has_spell(creature, form) {
        env.call(PartyCall::SetForm { creature, form });
    }
    Ok(ok())
}

#[cfg(test)]
mod tests;
