//! The journal, party, faction, gold, item, text and misc routines tsl-nwscript's
//! `journal_routines`, `party_routines`, `factions`, `holdings` and `text_routines` hold
//! (srv-cre-script-routines-party-journal-items), run by the script host: each lift's handler over the
//! simulation. the standalone flow runs once over a copy of what it may change; only when the simulation could
//! make every call is the copy kept, so a routine is made whole or "not modelled" (with the call that
//! is missing) and nothing of it is left half done.
//!
//! Answered here (the routines no older arm of the host answers):
//! - **the world journal** (AddJournalWorldEntry(Strref), DeleteJournalWorldEntry(Strref)
//! DeleteJournalWorldAllEntries): tsl-module's CSWSModule journal over [`Kept::world_journal`] (the
//! module's, emptied when the module changes); the messages to the player (the module's own and the
//! handler's) are kept for a viewer (`take_told`), and every "cleared" message counts in
//! `Party::journal_world_cleared` as journal.rs counted them. A removal whose search reads the slot
//! past the last entry is "not modelled" (tsl-module's `Unknown`), as before.
//! - **SetJournalQuestEntryPicture**: the pops and the choice of creatures; the write is a named
//! integer of CSWSScriptVarTable, which the simulation doesn't keep: "not modelled" whenever a
//! creature would get it.
//! - **RebuildPartyTable**: the module's tag table (module_tags.rs) and the party table's
//! availability; a creature found for an NPC (puppet 0) is that number's creature
//! (`Party::npc_objects`, `puppet_objects`).
//! - **AddToParty / RemoveFromParty, SurrenderByFaction / ChangeFactionByFaction, SetFormation
//! SetCurrentForm**: the pops and conditions; the faction lists of player factions, the combat state
//! and visible list updates, SetFormation's actions and HasSpell have no simulation yet: such a call
//! is "not modelled" (one that does nothing is answered).
//! - **GetItemComponent, GetItemComponentPieceValue, GetChemicals, GetChemicalPieceValue**: their
//! handlers pop an object nwscript.nss doesn't pass (the caller's slot): "not modelled".
//! **ChangeItemCost** (a leaked item that takes an object id, the base item's cost): "not modelled".
//! - **the text routines**: TestStringAgainstPattern (expression.rs), GetStringByStrRef (the install's
//! dialog.tlk), RandomName (a names.ltr through tsl-world's CSWNameGen lift, with NameFilter.2da and
//! the server's rand seed; TSL ships none, so "not modelled" as the game faults), GetTransitionTarget (a trigger's LinkedTo through the tag table, a door's
//! linked door), the floating texts and SendMessageToPC (kept for a viewer, `take_told`)
//! WriteTimestampedLogEntry's unwritten line (kept); UnlockAllSongs' ini write is kept
//! (`Kept::settings`), never made (the player's swkotor2.ini is not the
//! simulation's to write); SetTime sets the server's clock and keeps the
//! module's time of day message.
//!
//! The older arms keep the rest: host.rs (AddPartyMember, RemovePartyMember, RemoveNPCFromPartyToBase
//! SpawnAvailableNPC, SetPartyLeader, SwitchPlayerCharacter, ShowPartySelectionGUI, PrintString
//! PrintFloat), party_world.rs (AddPartyPuppet, SpawnAvailablePUP, GetPUPOwner), journal.rs
//! (RemoveJournalQuestEntry, GetJournalQuestExperience), script_state.rs (GetGold, TakeGoldFromCreature
//! GiveGoldToCreature), script_misc.rs (GetGoldPieceValue), items.rs (GiveItem), pazaak.rs (PlayPazaak)
//! dialogue.rs (GetMatchedSubstring) and actions.rs (the surrenders).

use tsl_module::module_runtime::journal::{self as world_journal, Entries, Message};
use tsl_nwscript::commands::factions::{self as faction_lift, FactionCall, FactionRoutines};
use tsl_nwscript::commands::holdings::{self as holdings_lift, HoldingsCall, HoldingsEnv};
use tsl_nwscript::commands::journal_routines::{self as journal_lift, JournalCall, JournalEnv, Player};
use tsl_nwscript::commands::party_routines::{self as party_lift, PartyCall, PartyEnv};
use tsl_nwscript::commands::presentation::{Args, Done};
use tsl_nwscript::commands::script_routines::Obj;
use tsl_nwscript::commands::text_routines::{self as text_lift, TextCall, TextEnv, Transition};
use tsl_nwscript::commands::{INVALID, kind};
use tsl_nwscript::vm::Value;
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::script::{Answer, Observer, Runner};

/// How many told messages are kept for a viewer that does not take them.
pub const KEEP: usize = 4096;

/// What a viewer may show of these routines (the client's half).
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// The world journal's messages: the module's own (tsl-module) and the handlers'.
    WorldJournal(Message),
    /// A text routine's call that reaches the client or the log.
    Text(TextCall),
}

/// The state these routines keep on the server.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    /// The module's world journal, as tsl-module keeps it.
    pub world_journal: Entries,
    /// What the client or the log is told, oldest first, until a viewer takes it.
    pub told: Vec<Told>,
    /// UnlockAllSongs' writes, as the settings would take them (file, section, key, value).
    pub settings: Vec<(String, String, String, String)>,
}

/// The routines this module answers.
pub const ROUTINES: &[&str] = &[
    "AddJournalWorldEntry",
    "AddJournalWorldEntryStrref",
    "DeleteJournalWorldEntry",
    "DeleteJournalWorldEntryStrref",
    "DeleteJournalWorldAllEntries",
    "SetJournalQuestEntryPicture",
    "AddToParty",
    "RemoveFromParty",
    "RebuildPartyTable",
    "SetFormation",
    "SetCurrentForm",
    "SurrenderByFaction",
    "ChangeFactionByFaction",
    "SurrenderToEnemies",
    "SurrenderRetainBuffs",
    "GetItemComponent",
    "GetItemComponentPieceValue",
    "GetChemicals",
    "GetChemicalPieceValue",
    "ChangeItemCost",
    "TestStringAgainstPattern",
    "GetStringByStrRef",
    "RandomName",
    "GetTransitionTarget",
    "FloatingTextStrRefOnCreature",
    "FloatingTextStringOnCreature",
    "SendMessageToPC",
    "WriteTimestampedLogEntry",
    "UnlockAllSongs",
    "SetTime",
];

/// The told messages since a viewer last took them.
pub fn take_told(r: &mut Runner) -> Vec<Told> {
    std::mem::take(&mut r.server.journal_party.told)
}

/// One of `ROUTINES`, answered; None for another routine.
pub fn answer(runner: &mut Runner, observer: &mut dyn Observer, me: u32, name: &str, a: &[Value]) -> Option<Answer> {
    if !ROUTINES.contains(&name) {
        return None;
    }
    let routine = crate::presentation::routine_of(name)?;
    let argc = a.len() as i32;
    Some(if journal_lift::handler_of(routine).is_some() {
        journal(runner, routine, argc, a)
    } else if party_lift::handler_of(routine).is_some() {
        party(runner, routine, argc, a)
    } else if faction_lift::handler_of(routine).is_some() {
        factions(runner, observer, me, routine, argc, a)
    } else if holdings_lift::handler_of(routine).is_some() {
        holdings(runner, me, routine, argc, a)
    } else {
        text(runner, routine, argc, a)
    })
}

/// A handler's end as the host answers it.
fn ended(done: Done) -> Answer {
    if done.code != 0 { Answer::Fail(done.code) } else { Answer::Push(done.push.into_iter().collect()) }
}

fn keep(told: &mut Vec<Told>, more: impl IntoIterator<Item = Told>) {
    told.extend(more);
    if told.len() > KEEP {
        let over = told.len() - KEEP;
        told.drain(..over);
    }
}

/// The player as the handlers walk the server's list: one, whose game object is the creature it
/// controls.
fn player(runner: &Runner) -> Player {
    let id = runner.server.party.controlled_creature();
    let creature = runner.creature_of(id).is_some();
    Player { handle: 0, object: (runner.object_kind(id).is_some()).then_some(id), creature }
}

// --- the journal ---------------------------------------------------------------------------------

struct Journals<'a> {
    runner: &'a Runner,
    entries: Entries,
    told: Vec<Told>,
    cleared: u32,
    missing: Option<&'static str>,
}

impl Journals<'_> {
    fn module_sent(&mut self) {
        for (_, m) in std::mem::take(&mut self.entries.sent) {
            if m == Message::Cleared {
                self.cleared += 1;
            }
            self.told.push(Told::WorldJournal(m));
        }
    }
}

impl JournalEnv for Journals<'_> {
    fn has_module(&mut self) -> bool {
        true
    }
    fn has_message(&mut self) -> bool {
        true
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.runner.server.clock.world_time().unwrap_or_else(|| {
            self.missing.get_or_insert("the world time");
            (0, 0)
        })
    }
    fn players(&mut self) -> Option<Vec<Player>> {
        Some(vec![player(self.runner)])
    }
    fn quest_experience(&mut self, _: &str) -> i32 {
        self.missing.get_or_insert("global.jrl's experience (journal.rs answers GetJournalQuestExperience)");
        0
    }
    fn creature(&mut self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }
    fn faction_members(&mut self, _: u32) -> Option<Vec<u32>> {
        self.missing.get_or_insert("CSWSFaction's member list");
        None
    }
    fn call(&mut self, call: JournalCall) {
        if self.missing.is_some() {
            return;
        }
        let bytes = |s: &str| s.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>();
        match call {
            JournalCall::AddWorldEntry { index, text, title, day, time } => {
                world_journal::add_world_journal_entry(&mut self.entries, index as u32, &bytes(&text), &bytes(&title), day, time);
                self.module_sent();
            }
            JournalCall::AddWorldEntryStrref { strref, title, day, time } => {
                world_journal::add_world_journal_entry_strref(&mut self.entries, strref as u32, title as u32, day, time);
                self.module_sent();
            }
            JournalCall::RemoveWorldEntry { index } | JournalCall::RemoveWorldEntryStrref { strref: index } => {
                let strref = matches!(call, JournalCall::RemoveWorldEntryStrref { .. });
                match world_journal::remove_world_journal_entry(&mut self.entries, index as u32, strref) {
                    Ok(()) => self.module_sent(),
                    Err(why) => {
                        self.missing.get_or_insert(why.0);
                    }
                }
            }
            JournalCall::ClearWorldJournal => {
                world_journal::clear_world_journal(&mut self.entries);
                self.module_sent();
            }
            JournalCall::SendWorldEntry { index, text, title, day, time, .. } => {
                self.told.push(Told::WorldJournal(Message::Added { index: index as u32, name: bytes(&text), text: bytes(&title), a: day, b: time }))
            }
            JournalCall::SendWorldEntryStrref { strref, title, day, time, .. } => {
                self.told.push(Told::WorldJournal(Message::AddedStrref { strref: strref as u32, b: title as u32, a: day, c: time }))
            }
            JournalCall::SendWorldEntryRemoved { index, .. } => self.told.push(Told::WorldJournal(Message::Removed(index as u32))),
            JournalCall::SendWorldEntryStrrefRemoved { strref, .. } => self.told.push(Told::WorldJournal(Message::RemovedStrref(strref as u32))),
            JournalCall::SendWorldJournalCleared { .. } => {
                self.cleared += 1;
                self.told.push(Told::WorldJournal(Message::Cleared));
            }
            JournalCall::RemoveQuest { .. } => {
                self.missing.get_or_insert("the quest journal's removal (journal.rs answers RemoveJournalQuestEntry)");
            }
            JournalCall::SetLocalInt { .. } => {
                self.missing.get_or_insert("CSWSScriptVarTable's named integers (the simulation keeps the indexed locals only)");
            }
        }
    }
}

fn journal(runner: &mut Runner, routine: u16, argc: i32, a: &[Value]) -> Answer {
    let mut entries = runner.server.journal_party.world_journal.clone();
    entries.message = true;
    entries.players = vec![0];
    if player(runner).object.is_none() {
        entries.players.clear();
    }
    let mut env = Journals { runner: &*runner, entries, told: Vec::new(), cleared: 0, missing: None };
    let Some(r) = journal_lift::run(routine, argc, &mut Args::new(a), &mut env) else { return Answer::NotModelled("not a journal routine") };
    if let Some(why) = env.missing {
        return Answer::NotModelled(why);
    }
    let done = match r {
        Ok(d) => d,
        Err(journal_lift::Declined::EmptyPlot) => return Answer::NotModelled("SetJournalQuestEntryPicture's %s of an empty plot (maybe a null pointer)"),
    };
    let Journals { entries, told, cleared, .. } = env;
    if done.code == 0 {
        let s = &mut runner.server;
        s.journal_party.world_journal = Entries { sent: Vec::new(), ..entries };
        s.party.journal_world_cleared += cleared;
        keep(&mut s.journal_party.told, told);
    }
    ended(done)
}

// --- the party -----------------------------------------------------------------------------------

struct Party<'a> {
    runner: &'a Runner,
    npc_objects: Vec<(i32, u32)>,
    puppet_objects: Vec<(i32, u32)>,
    forms: Vec<(u32, i32)>,
    missing: Option<&'static str>,
}

impl PartyEnv for Party<'_> {
    fn creature(&mut self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }
    fn creature_dword(&mut self, creature: u32, offset: usize) -> u32 {
        let Some(c) = self.runner.creature_of(creature) else { return 0 };
        match offset {
            // as the simulation reads it: the stats' IsPC.
            party_lift::CREATURE_CONTROLLED => c.data.stats.is_pc,
            party_lift::CREATURE_PARTY_MEMBER => c.data.party_member,
            _ => {
                self.missing.get_or_insert("a creature field");
                0
            }
        }
    }
    fn has_faction(&mut self, creature: u32) -> bool {
        self.runner.creature_of(creature).is_some_and(|c| c.data.stats.faction != u32::MAX)
    }
    fn client_creature(&mut self, _: u32) -> bool {
        false
    }
    fn npc_object(&mut self, npc: i32) -> u32 {
        self.runner.server.party.creature_of_npc(npc).unwrap_or(INVALID)
    }
    fn puppet_number(&mut self, _: u32) -> i32 {
        self.missing.get_or_insert("a puppet's number (party_world.rs answers GetPUPOwner)");
        -1
    }
    fn puppet_owner(&mut self, _: i32) -> Option<u32> {
        None
    }
    fn client_id(&mut self, id: u32) -> u32 {
        id
    }
    fn client_slots(&mut self) -> Vec<u32> {
        self.runner.server.party.client_slots.clone()
    }
    fn server_creature_of_client(&mut self, id: u32) -> Option<u32> {
        Some(id)
    }
    fn dead(&mut self, _: u32) -> bool {
        false
    }
    fn current_hit_points(&mut self, _: u32) -> i16 {
        1
    }
    fn table_and_module(&mut self) -> bool {
        self.runner.server.party.table.is_some()
    }
    fn object_by_tag(&mut self, tag: &str) -> u32 {
        match crate::module_tags::object_by_tag(&self.runner.server.module.tags, tag.as_bytes(), 0) {
            Ok(id) => id,
            Err(_) => {
                self.missing.get_or_insert("the module's tag table");
                INVALID
            }
        }
    }
    fn npc_available(&mut self, npc: i32) -> bool {
        let table = self.runner.server.party.table.as_ref();
        usize::try_from(npc).ok().and_then(|i| table?.npcs.get(i)).is_some_and(|n| n.available)
    }
    fn puppet_available(&mut self, puppet: i32) -> bool {
        let table = self.runner.server.party.table.as_ref();
        usize::try_from(puppet).ok().and_then(|i| table?.puppets_available.get(i)).is_some_and(|n| n.available)
    }
    fn has_spell(&mut self, creature: u32, spell: i32) -> bool {
        let Some(c) = self.runner.creature_of(creature) else { return false };
        let r = &c.data.stats.rules;
        let count = usize::from(r.class_count).min(r.classes.len());
        r.classes[..count].iter().any(|cl| cl.known.iter().any(|list| list.contains(&spell)))
            || r.spell_like.iter().any(|sl| sl.spell as i32 == spell)
    }
    fn call(&mut self, call: PartyCall) -> u32 {
        match call {
            // The table's entry: a member's is the party's own creature (Party::creatures); a
            // member whose creature is another object can't be held apart from it here.
            PartyCall::SetNpcObject { npc, id } => match self.runner.server.party.creature_of_npc(npc) {
                Some(member) if member == id => {}
                Some(_) => {
                    self.missing.get_or_insert("a member's creature replaced by another object of its tag");
                }
                None => self.npc_objects.push((npc, id)),
            },
            PartyCall::SetPuppetObject { puppet, id } => self.puppet_objects.push((puppet, id)),
            PartyCall::JoinFaction { .. } | PartyCall::LeaveFaction { .. } => {
                self.missing.get_or_insert("CSWSFaction's member lists for a player's faction");
            }
            PartyCall::SetFormation { .. } => {
                self.missing.get_or_insert("CSWSCreature::SetFormation's actions (tsl-party formation.rs has no simulation adapter)");
            }
            PartyCall::SetForm { creature, form } => {
                self.forms.push((creature, form));
            }
            _ => {
                self.missing.get_or_insert("a party table call the older arms make");
            }
        }
        0
    }
}

fn party(runner: &mut Runner, routine: u16, argc: i32, a: &[Value]) -> Answer {
    let mut env = Party { runner: &*runner, npc_objects: Vec::new(), puppet_objects: Vec::new(), forms: Vec::new(), missing: None };
    let Some(done) = party_lift::run(routine, argc, &mut Args::new(a), &mut env) else { return Answer::NotModelled("not a party routine") };
    if let Some(why) = env.missing {
        return Answer::NotModelled(why);
    }
    let Party { npc_objects, puppet_objects, forms, .. } = env;
    let p = &mut runner.server.party;
    p.npc_objects.extend(npc_objects);
    p.puppet_objects.extend(puppet_objects);
    for (creature, form) in forms {
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature))) {
            c.data.current_form = form as u32;
        }
    }
    ended(done)
}

// --- the factions --------------------------------------------------------------------------------

struct Factions<'a> {
    runner: &'a Runner,
    me: u32,
    calls: Vec<FactionCall>,
}

fn object_of(runner: &Runner, id: u32) -> Option<Obj> {
    if id == INVALID {
        return None;
    }
    let k = runner.object_kind(id)?;
    let thing = runner.thing(id);
    Some(Obj { kind: k, sws: k > kind::AREA, creature: matches!(thing, Some(Thing::Creature(_))), trigger: matches!(thing, Some(Thing::Trigger(_))) })
}

impl FactionRoutines for Factions<'_> {
    fn caller(&self) -> (i32, u32) {
        (1, self.me)
    }
    fn object(&mut self, id: u32) -> Option<Obj> {
        object_of(self.runner, id)
    }
    fn area_of(&mut self, id: u32) -> Option<u32> {
        // AsSWSObject's GetArea: the simulation's one area holds every object it has.
        let area = self.runner.server.area.as_ref()?;
        area.get(ObjectId(id)).is_some().then_some(area.header.id.0)
    }
    fn has_manager(&mut self) -> bool {
        true
    }
    fn faction_exists(&mut self, n: i32) -> bool {
        (1..=self.runner.server.factions.count).contains(&n)
    }
    fn area_objects(&mut self, _: u32) -> Vec<u32> {
        let Some(area) = self.runner.server.area.as_ref() else { return Vec::new() };
        area.list.iter().map(|id| id.0).collect()
    }
    fn creature_faction(&mut self, id: u32) -> Option<i32> {
        self.runner.creature_of(id).map(|c| c.data.stats.faction as i32)
    }
    fn player_character(&mut self, creature: u32) -> i32 {
        self.runner.creature_of(creature).map_or(0, |c| c.data.stats.is_pc as i32)
    }
    fn call(&mut self, call: FactionCall) {
        self.calls.push(call);
    }
}

fn factions(runner: &mut Runner, observer: &mut dyn Observer, me: u32, routine: u16, argc: i32, a: &[Value]) -> Answer {
    let mut env = Factions { runner: &*runner, me, calls: Vec::new() };
    let Some(r) = faction_lift::run(routine, argc, &mut Args::new(a), &mut env) else { return Answer::NotModelled("not a faction routine") };
    let calls = env.calls;
    let done = match r {
        Ok(done) => done,
        Err(faction_lift::Declined::NoFaction) => return Answer::NotModelled("a faction the manager doesn't have (AddMember on null)"),
    };
    for call in calls {
        match call {
            FactionCall::AddMember { faction, creature } => {
                if let Some(area) = runner.server.area.as_mut()
                    && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(creature))
                    && c.data.stats.is_pc == 0
                {
                    c.data.stats.faction = faction as u32;
                }
            }
            FactionCall::StopCombat { creature } => {
                crate::combat::set_combat_state(runner, creature, 0, 1, 0, observer);
                let _ = crate::combat::cancel_combat(runner, creature, 0, observer);
            }
            FactionCall::ClearActions { creature } => {
                runner.app_clear_all_actions(creature);
            }
            FactionCall::ReleaseAttackers { creature } => {
                crate::combat::release_attackers(runner, creature, observer);
            }
            FactionCall::ClearVisible { creature } => {
                if let Some(st) = runner.server.states.get_mut(&creature) {
                    st.perception.visible.clear();
                }
            }
            FactionCall::UpdateVisible { creature } => {
                let _ = crate::perception::update(runner, creature, 0);
            }
            FactionCall::SurrenderAction { creature } => {
                runner.queue_mut(creature).add(
                    tsl_nwscript::commands::actions::kind::SURRENDER,
                    tsl_nwscript::commands::actions::GROUP_NEW,
                    Vec::new(),
                );
            }
            FactionCall::Surrender { creature, retain_buffs } => {
                crate::combat::surrender_creature(runner, creature, retain_buffs, observer);
            }
        }
    }
    ended(done)
}

// --- gold and items ------------------------------------------------------------------------------

struct Holdings<'a> {
    runner: &'a Runner,
    me: u32,
    missing: Option<&'static str>,
}

impl HoldingsEnv for Holdings<'_> {
    fn caller(&self) -> u32 {
        self.me
    }
    fn get_gold(&mut self, _: u32) -> Option<i32> {
        None
    }
    fn get_chemicals(&mut self, _: u32) -> Option<i32> {
        None
    }
    fn item_cost(&mut self, _: u32) -> Option<Option<u32>> {
        None
    }
    fn creature(&mut self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }
    fn creature_gold(&mut self, _: u32) -> i32 {
        self.missing.get_or_insert("gold (script_state.rs answers TakeGoldFromCreature)");
        0
    }
    fn creature_dword(&mut self, _: u32, _: usize) -> u32 {
        0
    }
    fn object(&mut self, id: u32) -> Option<Obj> {
        object_of(self.runner, id)
    }
    fn placeable_holds_items(&mut self, _: u32) -> bool {
        false
    }
    fn container_base(&mut self, _: u32) -> bool {
        false
    }
    fn item_repository(&mut self, _: u32) -> bool {
        false
    }
    fn item_possessor(&mut self, _: u32) -> Option<u32> {
        None
    }
    fn call(&mut self, call: HoldingsCall) {
        self.missing.get_or_insert(match call {
            HoldingsCall::ItemCost { .. } => "ChangeItemCost's item (a new object id, never freed) and its base item's cost",
            _ => "a gold or item call the older arms make",
        });
    }
}

fn holdings(runner: &mut Runner, me: u32, routine: u16, argc: i32, a: &[Value]) -> Answer {
    // GetItemComponent, GetChemicals and the two piece values pop an object nwscript.nss doesn't
    // declare: the caller's slot, which the host doesn't have.
    if a.is_empty() && matches!(routine, 771 | 772 | 774 | 775) {
        return Answer::NotModelled("the handler pops an object nwscript.nss doesn't pass (the caller's slot)");
    }
    let mut env = Holdings { runner: &*runner, me, missing: None };
    let Some(r) = holdings_lift::run(routine, argc, &mut Args::new(a), &mut env) else { return Answer::NotModelled("not a gold or item routine") };
    if let Some(why) = env.missing {
        return Answer::NotModelled(why);
    }
    match r {
        Ok(done) => ended(done),
        Err(_) => Answer::NotModelled("a read the simulation can't make"),
    }
}

// --- the text, log and misc routines -------------------------------------------------------------

struct Texts<'a> {
    runner: &'a mut Runner,
    clock: crate::clock::WorldTimer,
    told: Vec<Told>,
    settings: Vec<(String, String, String, String)>,
    missing: Option<&'static str>,
}

impl TextEnv for Texts<'_> {
    fn logging(&mut self) -> bool {
        false
    }
    fn talk_table(&mut self, strref: i32) -> Option<String> {
        let talk = crate::dialogue::talk_table(self.runner)?;
        // CTlkTable::Fetch(strref, &text, 0): FetchInternal of the normal file (the "[%d]" prefix of
        // the talk table's debug flag is off).
        let text = tsl_world::loc::Talk::fetch(&*talk, strref as u32, 0);
        Some(text.iter().map(|&b| b as char).collect())
    }
    fn random_name(&mut self) -> Option<String> {
        let server = &mut self.runner.server;
        let table = server.resman.read(text_lift::NAME_TABLE, tsl_formats::ResType(2036)).ok().flatten().and_then(|d| tsl_world::chargen::Ltr::parse(&d))?;
        let filter: Vec<Vec<u8>> = server
            .resman
            .read("namefilter", tsl_formats::ResType(2017))
            .ok()
            .flatten()
            .and_then(|d| tsl_world::c2da::C2da::load(&d).ok())
            .map(|t| {
                (0..t.rows())
                    .filter_map(|r| {
                        let (v, found) = t.string_entry(r, b"Name");
                        found.then(|| v.to_ascii_lowercase())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let filtered = |name: &[u8]| filter.iter().any(|f| *f == name.to_ascii_lowercase());
        let mut rand = tsl_world::chargen::Rand(server.rand_seed);
        let name = tsl_world::chargen::random_name(&table, 0, &mut rand, &filtered);
        server.rand_seed = rand.0;
        Some(name.iter().map(|&b| b as char).collect())
    }
    fn matched_strings(&mut self) -> Option<Vec<String>> {
        self.missing.get_or_insert("the matched strings (dialogue.rs answers GetMatchedSubstring)");
        None
    }
    fn transition(&mut self, id: u32) -> Option<Transition> {
        Some(match self.runner.thing(id)? {
            Thing::Trigger(t) => Transition::Trigger { flags: t.linked_to_flags, linked_to: t.linked_to.iter().map(|&b| b as char).collect() },
            Thing::Door(_) => Transition::Door,
            _ => Transition::Other,
        })
    }
    fn waypoint(&mut self, tag: &str) -> u32 {
        let runner = &*self.runner;
        let type_of = |id: u32| runner.object_kind(id);
        match crate::module_tags::waypoint_by_tag(&runner.server.module.tags, tag.as_bytes(), &type_of) {
            Ok(id) => id,
            Err(_) => {
                self.missing.get_or_insert("the module's tag table");
                INVALID
            }
        }
    }
    fn object_by_tag(&mut self, tag: &str) -> u32 {
        match crate::module_tags::object_by_tag(&self.runner.server.module.tags, tag.as_bytes(), 0) {
            Ok(id) => id,
            Err(_) => {
                self.missing.get_or_insert("the module's tag table");
                INVALID
            }
        }
    }
    fn linked_door(&mut self, door: u32) -> Option<u32> {
        self.runner.server.area.as_ref()?.linked_door(ObjectId(door)).map(|d| d.0)
    }
    fn floating_target(&mut self, id: u32) -> bool {
        object_of(self.runner, id).is_some_and(|o| o.kind == kind::CREATURE && o.sws)
    }
    fn client_player(&mut self, id: u32) -> Option<u32> {
        (id == self.runner.server.party.controlled_creature()).then_some(0)
    }
    fn creature(&mut self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.clock.world_time().unwrap_or_else(|| {
            self.missing.get_or_insert("the world time");
            (0, 0)
        })
    }
    fn has_module(&mut self) -> bool {
        true
    }
    fn call(&mut self, call: TextCall) {
        match call {
            TextCall::SetTime { hour, minute, second, millisecond } => {
                let mut t = self.clock.world_timer();
                if t.set_time(hour, minute, second, millisecond).is_err() {
                    self.missing.get_or_insert("SetTime on a timer it faults on");
                    return;
                }
                self.clock = crate::clock::WorldTimer::from_world_timer(&t);
            }
            TextCall::WriteIni { file, section, key, value } => self.settings.push((file.into(), section.into(), key.into(), value)),
            call => self.told.push(Told::Text(call)),
        }
    }
}

fn text(runner: &mut Runner, routine: u16, argc: i32, a: &[Value]) -> Answer {
    let clock = runner.server.clock;
    let seed = runner.server.rand_seed;
    let mut env = Texts { runner: &mut *runner, clock, told: Vec::new(), settings: Vec::new(), missing: None };
    let r = text_lift::run(routine, argc, &mut Args::new(a), &mut env);
    let Texts { clock, told, settings, missing, .. } = env;
    let done = match (r, missing) {
        (_, Some(why)) => {
            runner.server.rand_seed = seed;
            return Answer::NotModelled(why);
        }
        (None, None) => return Answer::NotModelled("not a text routine"),
        (Some(Err(why)), None) => {
            runner.server.rand_seed = seed;
            return Answer::NotModelled(match why {
                text_lift::Declined::Unknown => "names.ltr (TSL ships none: the game reads through the missing table) or dialog.tlk",
                text_lift::Declined::Faults => "a pattern whose parse or test faults in the game",
                text_lift::Declined::NoModule => "SetTime without a module",
            });
        }
        (Some(Ok(done)), None) => done,
    };
    if done.code == 0 {
        let s = &mut runner.server;
        s.clock = clock;
        keep(&mut s.journal_party.told, told);
        s.journal_party.settings.extend(settings);
    }
    ended(done)
}
