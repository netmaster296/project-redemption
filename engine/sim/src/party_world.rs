//! tsl-party's `World` over the simulation: the
//! party table's script functions and the experience path run on tsl-world's creatures and the
//! sim's own party (`Party`), the standalone functions unchanged.
//!
//! [`PartyWorld`] is the trait's implementation. The party table is tsl-party's `Bytes`, laid out
//! as CSWPartyTable is, put together from the sim's party when the world is made (`load_table`:
//! the save's PartyTable, the creatures made for the NPC numbers, the puppets) and written back
//! when the call is over (`store_table`, only the fields the call changed, so what the sim keeps
//! in richer form - who leads, the members' creatures - is left alone). Creatures are
//! tsl-world's, read and written in the area; one the game loads and doesn't place (a template's
//! for AddAvailableNPCByTemplate, an NPC's or a puppet's before it is put into the area) is held
//! aside in `loose` until `add_to_area` or `delete_creature`. tsl-rules reads a creature through a
//! `RulesView` over the area's creatures and the loose ones.
//!
//! What the game does and the sim has no model of is recorded in `Party::calls` and left out:
//! the client's feedback messages and GUI notices, the achievements, (an NPC's
//! alignment from its influence), a creature's effects removed, ForceEquipClothing, the stealth
//! mode, the client creature's puppet flag. A level taken from the stats' level list or lost, and
//! the experience table's end, give `Left` (the script's call is "not modelled").
//!
//! The script routines (`answer`): GiveXPToCreature, GivePlotXP, SetXP, AddAvailableNPCByTemplate
//! / ByObject, RemoveAvailableNPC, AddAvailablePUPByTemplate / ByObject, AssignPUP
//! SpawnAvailablePUP, AddPartyPuppet, GetPUPOwner, GetIsPuppet, SetSoloMode, SetInfluence and
//! ModifyInfluence. A script the standalone code runs (k_level_dlg) runs after the call, as the
//! host's own ExecuteScript runs one.

use std::collections::BTreeMap;

use tsl_nwscript::commands::INVALID as OBJECT_INVALID;
use tsl_nwscript::commands::globals;
use tsl_nwscript::commands::locals;
use tsl_nwscript::vm::{Value, Vm};
use tsl_party::table::{self as ptable, puppet_of};
use tsl_party::xp::{give_party_xp, plot_xp, set_experience};
use tsl_party::{Answer, Bytes, Character, INVALID, Left, NPCS, PUPPETS, Row, Table, TwoDa, Vec3, Width, World, at, dword, element, int, members, set_dword};
use tsl_rules::{CreatureStats, Tables};
use tsl_world::ObjectId;
use tsl_world::rules_view::RulesView;

use crate::area::Thing;
use crate::host::Host;
use crate::script::{Answer as HostAnswer, Quiet, Runner};
use crate::server::Server;

/// The routines this module answers.
pub const ROUTINES: &[&str] = &[
    "GiveXPToCreature",
    "GivePlotXP",
    "SetXP",
    "AddAvailableNPCByTemplate",
    "AddAvailableNPCByObject",
    "RemoveAvailableNPC",
    "AddAvailablePUPByTemplate",
    "AddAvailablePUPByObject",
    "AssignPUP",
    "SpawnAvailablePUP",
    "AddPartyPuppet",
    "GetPUPOwner",
    "GetIsPuppet",
    "SetSoloMode",
    "SetInfluence",
    "ModifyInfluence",
    "SetPlanetSelectable",
    "GetPlanetSelectable",
    "SetPlanetAvailable",
    "GetPlanetAvailable",
    "GetSelectedPlanet",
];

pub const PUPPET_FLAG: (u16, u8) = (0x11fc, 4);
/// CSWSObject : the raised flag (GetNPCObject sets it with the resurrection effect).
pub const RAISED_FLAG: (u16, u8) = (0xf4, 4);

/// What the standalone party code asked of the game that the simulation records and doesn't carry out.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// `CSWSCreature::SendFeedbackMessage(message, data)` with the integer, when there is one.
    Feedback { creature: u32, message: u32, integer: Option<i32> },
    /// The in-game GUI's notice : 2 experience, 9 and 10 influence
    /// gained and lost.
    Notice { kind: u32, value: i32 },
    /// The Steam achievement "achievement_<n>".
    Achievement(i32),
    /// A script the standalone code ran (`CVirtualMachine::RunScript(name, 0, 0)`).
    Script(String),
    /// A game call the simulation has no model of.
    NotModelled(&'static str),
    /// (the kill's experience message, CC kind 4: tsl-net's `K04`) to the player's
    /// client: the killer or the player's creature the experience is told to, the dead creature and
    /// the amount before its rounding.
    KillMessage { recipient: u32, creature: u32, xp: i32 },
    /// A mine's blast attempt on a door: the line "Attempt to blast
    /// lock <result>: <total> ( 20 + <rank>/2 + mine strength(<roll>)) VS Lock DC of <dc>" appended to the in-game GUI's
    /// message buffer (tlk 0x1f617 with the custom tokens 1 to 6, AppendToMsgBuffer(line, 0x80, 0)).
    BlastMessage { success: bool, total: i32, rank: i32, roll: i32, dc: u32 },
    /// One call of (kill_xp.rs): the dead creature and the log line with its inputs
    /// and what it decided.
    Kill { creature: u32, line: String },
    /// `CSWSCreature::SendFeedbackMessage(message, data)` from an action handler (tsl-actions' `Feedback`), the
    /// message data's object 0 set (CSWCCMessageData::SetObjectID(0, object)) when there is one: sent to the creature's
    /// client only (GetClientObjectByObjectId, the player's creature here).
    ObjectFeedback { creature: u32, message: u32, object: Option<u32> },
    /// Trap/mine detected via Awareness.
    TrapDetected { creature: u32, trigger: u32, roll: i32, rank: i32, dc: i32 },
    /// Skill check broadcast (`BroadcastSkillData`, CC kind 9: Security unlock/lock, Demolitions, etc.).
    SkillData { id: u32, objects: Vec<u32>, integers: Vec<Option<i32>> },
    /// Combat/effect feedback message (`CSWSCreature::SendFeedbackMessage` / `AddFeedbackMessage`:
    /// `0x3e` damage immunity, `0x3f`/`0x42` damage resistance & shields, `0x40`/`0x43` reduction,
    /// `0x44` spell immunity, `0x8e` on-hit, etc.).
    CombatFeedback { message: u16, objects: Vec<u32>, integers: Vec<i32>, floats: Vec<f32> },
    /// Saving throw roll broadcast (`saves.rs` -> CC kind 7, `ClientFeedback::K07`).
    SaveRoll { creature: u32, save: u8, kind: u8, roll: u8, bonus: i8, base: i8, dc: u8 },
}

/// A creature the game has loaded and not put anywhere.
struct Loose {
    data: tsl_world::Creature,
    vars: Option<locals::Image>,
    /// The AI level it was given before it joined the area (the AI master's lists take it then).
    ai_level: Option<usize>,
}

/// tsl-party's `World` over the simulation, for the length of one call.
pub struct PartyWorld<'a> {
    pub runner: &'a mut Runner,
    table: Bytes,
    start: Bytes,
    /// The table's layout (tsl-party's `Table::max_members`): `Party::member_cap`.
    layout: i32,
    loose: BTreeMap<u32, Loose>,
    calls: Vec<Call>,
    scripts: Vec<String>,
    /// The client party's dwords the standalone PositionParty wrote (`Placement`); the formation's
    /// offsets and the rest read as the sim keeps them.
    client: BTreeMap<usize, u32>,
    /// The follow points after a reset: (position, yaw).
    points: Option<(Vec3, f32)>,
    /// The kill's experience in progress (kill_xp.rs).
    pub(crate) kill: Option<crate::kill_xp::Reading>,
}

// --- the table ------------------------------------------------------------------------------

/// The party table as CSWPartyTable lays it out, from the sim's party (the fields tsl-party reads
/// or writes; the rest stay zero).
fn load_table(s: &Server) -> Bytes {
    let mut t = Bytes::default();
    ptable::clear_npc_objects(&mut t);
    ptable::clear_puppet_objects(&mut t);
    for slot in 0..s.party.member_cap() as i32 {
        set_dword(&mut t, element(at::MEMBERS, slot), u32::MAX);
    }
    set_dword(&mut t, at::LEADER, u32::MAX);
    set_dword(&mut t, at::CONTROLLED, u32::MAX);
    for npc in 0..NPCS {
        set_dword(&mut t, element(at::INFLUENCE, npc), u32::MAX);
        tsl_party::set_byte(&mut t, at::SELECTABLE + npc as usize, 1);
    }
    let p = &s.party;
    let exists = |id: u32| s.area.as_ref().is_some_and(|a| a.creature(ObjectId(id)).is_some());
    for npc in 0..NPCS {
        if let Some(id) = p.creature_of_npc(npc).or_else(|| p.npc_objects.get(&npc).copied()).filter(|&id| exists(id)) {
            set_dword(&mut t, element(at::NPC_OBJECTS, npc), id);
        }
    }
    for (&puppet, &id) in &p.puppet_objects {
        if (0..PUPPETS).contains(&puppet) && exists(id) {
            set_dword(&mut t, element(at::PUPPET_OBJECTS, puppet), id);
        }
    }
    set_dword(&mut t, at::GAME_IN_PROGRESS, p.game_in_progress as u32);
    set_dword(&mut t, at::NEXT_PC, p.pc_cursor as u32);
    set_dword(&mut t, at::CREATED, 1);
    let Some(table) = p.table.as_ref() else { return t };
    let cap = p.member_cap();
    set_dword(&mut t, at::MEMBER_COUNT, table.members.len().min(cap) as u32);
    for (slot, m) in table.members.iter().take(cap).enumerate() {
        set_dword(&mut t, element(at::MEMBERS, slot as i32), m.npc as u32);
    }
    let puppet_room = if cap > 2 { 2 } else { 3 };
    set_dword(&mut t, at::PUPPET_COUNT, table.puppets.len().min(puppet_room) as u32);
    let puppets_at = if cap > 2 { at::PUPPETS_3 } else { at::PUPPETS };
    for (slot, &puppet) in table.puppets.iter().take(puppet_room).enumerate() {
        set_dword(&mut t, element(puppets_at, slot as i32), puppet as u32);
    }
    for (npc, a) in table.npcs.iter().take(NPCS as usize).enumerate() {
        set_dword(&mut t, element(at::AVAILABLE, npc as i32), a.available as u32);
        tsl_party::set_byte(&mut t, at::SELECTABLE + npc, a.selectable as u8);
    }
    for (npc, &v) in table.influence.iter().take(NPCS as usize).enumerate() {
        set_dword(&mut t, element(at::INFLUENCE, npc as i32), v as i32 as u32);
    }
    for (puppet, a) in table.puppets_available.iter().take(PUPPETS as usize).enumerate() {
        set_dword(&mut t, element(at::PUPPET_AVAILABLE, puppet as i32), a.available as u32);
        tsl_party::set_byte(&mut t, at::PUPPET_SELECTABLE + puppet, a.selectable as u8);
    }
    set_dword(&mut t, at::AI_STYLE, table.ai_state as u32);
    set_dword(&mut t, at::FOLLOW_STATE, table.follow_state as u32);
    set_dword(&mut t, at::LEADER, p.leader_npc() as u32);
    set_dword(&mut t, at::CONTROLLED, table.controlled_npc as u32);
    set_dword(&mut t, at::XP_POOL, table.xp_pool as i32 as u32);
    set_dword(&mut t, at::SOLO_MODE, table.solo_mode as u32);
    // The galaxy map: GlxyMapPlntMsk's low half is (the planets), the high half
    // (their selectable flags), GlxyMapSelPnt (CSWPartyTable's load, 0x5fb... : -1 when
    // the save has none).
    set_dword(&mut t, at::GALAXY_SELECTED, table.galaxy_map.map_or(u32::MAX, |m| m.selected as i32 as u32));
    if let Some(map) = table.galaxy_map.filter(|m| m.points == 0x10) {
        for planet in 0..16u32 {
            if map.planets >> planet & 1 != 0 {
                ptable::set_planet_available(&mut t, planet, 1);
            }
            if map.planets >> (planet + 16) & 1 != 0 {
                ptable::set_planet_selectable(&mut t, planet, 1);
            }
        }
    }
    t
}

/// The dwords of one field that changed between two tables.
fn changed(start: &Bytes, now: &Bytes, at: usize) -> Option<u32> {
    let (a, b) = (dword(start, at), dword(now, at));
    (a != b).then_some(b)
}

impl PartyWorld<'_> {
    /// What the call changed in the table, written into the sim's party.
    fn store_table(&mut self) {
        let (start, now) = (self.start.clone(), self.table.clone());
        let w_layout = self.layout.clamp(2, 3);
        let puppets_base = if w_layout > 2 { at::PUPPETS_3 } else { at::PUPPETS };
        let s = &mut self.runner.server;
        if let Some(v) = changed(&start, &now, at::GAME_IN_PROGRESS) {
            s.party.game_in_progress = v as i32;
        }
        if let Some(v) = changed(&start, &now, at::NEXT_PC) {
            s.party.pc_cursor = v as usize;
        }
        // The creatures made for the NPC numbers and puppets.
        for npc in 0..NPCS {
            let Some(id) = changed(&start, &now, element(at::NPC_OBJECTS, npc)) else { continue };
            if id == INVALID {
                s.party.npc_objects.remove(&npc);
            } else if s.party.creature_of_npc(npc).is_none() {
                s.party.npc_objects.insert(npc, id);
            }
        }
        for puppet in 0..PUPPETS {
            let Some(id) = changed(&start, &now, element(at::PUPPET_OBJECTS, puppet)) else { continue };
            if id == INVALID {
                s.party.puppet_objects.remove(&puppet);
            } else {
                s.party.puppet_objects.insert(puppet, id);
            }
        }
        // The members: the creatures lists follow the table's, as Runner::add_party_member and
        // remove_party_member keep them.
        let members_before: Vec<i32> = (0..int(&start, at::MEMBER_COUNT).clamp(0, w_layout)).map(|i| int(&start, element(at::MEMBERS, i))).collect();
        let members_after: Vec<i32> = (0..int(&now, at::MEMBER_COUNT).clamp(0, w_layout)).map(|i| int(&now, element(at::MEMBERS, i))).collect();
        if members_before != members_after {
            for &npc in members_before.iter().filter(|n| !members_after.contains(n)) {
                if let Some(id) = s.party.creature_of_npc(npc) {
                    if let Some(i) = s.party.creatures.iter().position(|&c| c == id) {
                        s.party.creatures.remove(i);
                        s.party.npcs.remove(i);
                    }
                    s.party.remove_character(id);
                    if s.party.controlled == Some(id) {
                        s.party.controlled = None;
                    }
                    // Only keep the creature in `npc_objects` if `now` still holds it (i.e. it was
                    // not also deleted by `remove_npc_object` in the same call).
                    if dword(&now, element(at::NPC_OBJECTS, npc)) == id {
                        s.party.npc_objects.insert(npc, id);
                    } else {
                        s.party.npc_objects.remove(&npc);
                    }
                }
            }
            for &npc in members_after.iter().filter(|n| !members_before.contains(n)) {
                let id = dword(&now, element(at::NPC_OBJECTS, npc));
                if id != INVALID && !s.party.creatures.contains(&id) {
                    s.party.creatures.push(id);
                    s.party.npcs.push(npc);
                    s.party.npc_objects.remove(&npc);
                }
            }
            if let Some(table) = s.party.table.as_mut() {
                let old = std::mem::take(&mut table.members);
                table.members = members_after
                    .iter()
                    .map(|&npc| tsl_formats::save::party::Member { npc: npc as i64, is_leader: old.iter().any(|m| m.npc == npc as i64 && m.is_leader) })
                    .collect();
            }
        }
        let Some(table) = s.party.table.as_mut() else { return };
        let fill = |v: &mut Vec<tsl_formats::save::party::Availability>, n: usize| {
            while v.len() < n {
                v.push(tsl_formats::save::party::Availability { available: false, selectable: true });
            }
        };
        for npc in 0..NPCS {
            if let Some(v) = changed(&start, &now, element(at::AVAILABLE, npc)) {
                fill(&mut table.npcs, NPCS as usize);
                table.npcs[npc as usize].available = v != 0;
            }
            if tsl_party::byte(&start, at::SELECTABLE + npc as usize) != tsl_party::byte(&now, at::SELECTABLE + npc as usize) {
                fill(&mut table.npcs, NPCS as usize);
                table.npcs[npc as usize].selectable = tsl_party::byte(&now, at::SELECTABLE + npc as usize) != 0;
            }
            if let Some(v) = changed(&start, &now, element(at::INFLUENCE, npc)) {
                while table.influence.len() < NPCS as usize {
                    table.influence.push(-1);
                }
                table.influence[npc as usize] = v as i32 as i64;
            }
        }
        for puppet in 0..PUPPETS {
            if let Some(v) = changed(&start, &now, element(at::PUPPET_AVAILABLE, puppet)) {
                fill(&mut table.puppets_available, PUPPETS as usize);
                table.puppets_available[puppet as usize].available = v != 0;
            }
            if tsl_party::byte(&start, at::PUPPET_SELECTABLE + puppet as usize) != tsl_party::byte(&now, at::PUPPET_SELECTABLE + puppet as usize) {
                fill(&mut table.puppets_available, PUPPETS as usize);
                table.puppets_available[puppet as usize].selectable = tsl_party::byte(&now, at::PUPPET_SELECTABLE + puppet as usize) != 0;
            }
        }
        let puppets_before = (0..int(&start, at::PUPPET_COUNT).clamp(0, 3)).map(|i| int(&start, element(puppets_base, i))).collect::<Vec<_>>();
        let puppets_after = (0..int(&now, at::PUPPET_COUNT).clamp(0, 3)).map(|i| int(&now, element(puppets_base, i))).collect::<Vec<_>>();
        if puppets_before != puppets_after {
            table.puppets = puppets_after.iter().map(|&p| p as i64).collect();
        }
        // The galaxy map (the game's save writer, 0x5f.. : bit n of the mask for planet n, bit n + 16
        // for its selectable flag, both when the dword is not zero).
        let planets_at = |t: &Bytes| (0..16u32).map(|p| (ptable::planet_available(t, p), ptable::planet_selectable(t, p))).collect::<Vec<_>>();
        if planets_at(&start) != planets_at(&now) || changed(&start, &now, at::GALAXY_SELECTED).is_some() {
            let mut mask = 0i64;
            for (planet, (available, selectable)) in planets_at(&now).into_iter().enumerate() {
                mask |= ((available != 0) as i64) << planet | ((selectable != 0) as i64) << (planet + 16);
            }
            table.galaxy_map = Some(tsl_formats::save::party::GalaxyMap { points: 0x10, planets: mask, selected: int(&now, at::GALAXY_SELECTED) as i64 });
        }
        if let Some(v) = changed(&start, &now, at::AI_STYLE) {
            table.ai_state = v as i32 as i64;
        }
        if let Some(v) = changed(&start, &now, at::FOLLOW_STATE) {
            table.follow_state = v as i32 as i64;
        }
        if let Some(v) = changed(&start, &now, at::XP_POOL) {
            table.xp_pool = v as i32 as i64;
        }
        if let Some(v) = changed(&start, &now, at::SOLO_MODE) {
            table.solo_mode = v != 0;
        }
        // SwitchPlayerCharacter's (the NPC whose creature the player plays) and the
        // leader's setter.
        if let Some(v) = changed(&start, &now, at::CONTROLLED) {
            table.controlled_npc = v as i32 as i64;
            // The rules read whenever they ask (GetMaxHitPoints, GetMaxForcePoints: a PC's follow its level-up records
            // only without an NPC played in its place): the server's rules table keeps the copy the loads and the saves ask.
            s.rules.played_npc = v as i32;
        }
        if let Some(v) = changed(&start, &now, at::LEADER) {
            for m in table.members.iter_mut() {
                m.is_leader = m.npc == v as i32 as i64;
            }
        }
    }

    /// The call is over: the table into the party, the recorded calls into its log.
    fn finish(&mut self) {
        self.store_table();
        let calls = std::mem::take(&mut self.calls);
        self.runner.server.party.calls.extend(calls);
    }

    pub(crate) fn call(&mut self, c: Call) {
        self.calls.push(c);
    }

    fn not_modelled(&mut self, what: &'static str) {
        self.calls.push(Call::NotModelled(what));
    }
}

/// Runs `f` on the party over the simulation. The scripts the standalone code asked to run come back
/// with the result, for the caller to run (the host runs them nested in its own call).
pub fn with_world<R>(runner: &mut Runner, f: impl FnOnce(&mut PartyWorld<'_>) -> R) -> (R, Vec<String>) {
    let table = load_table(&runner.server);
    let layout = runner.server.party.member_cap() as i32;
    let mut w = PartyWorld { runner, start: table.clone(), table, layout, loose: BTreeMap::new(), calls: Vec::new(), scripts: Vec::new(), client: BTreeMap::new(), points: None, kill: None };
    let out = f(&mut w);
    w.finish();
    let scripts = std::mem::take(&mut w.scripts);
    (out, scripts)
}

/// Vanilla KOTOR II `PARTYTABLE.res` slot index for Kreia (`NPC_KREIA = 6`).
pub const NPC_KREIA: i32 = 6;

/// Unconfigured `.utc` creature default (`NPC_AISTYLE_DEFAULT_ATTACK = 0`, deprecated in TSL).
pub const NPC_AISTYLE_UNCONFIGURED: u16 = 0;
/// `aiscripts.2da` row 0: Aggressive (`NPC_AISTYLE_PARTY_AGGRO = 9`).
pub const NPC_AISTYLE_PARTY_AGGRO: u16 = 9;
/// `aiscripts.2da` row 2: Ranged (`NPC_AISTYLE_PARTY_RANGED = 11`).
pub const NPC_AISTYLE_PARTY_RANGED: u16 = 11;
/// `aiscripts.2da` row 3: Stationary (`NPC_AISTYLE_PARTY_STATIONARY = 12`).
pub const NPC_AISTYLE_PARTY_STATIONARY: u16 = 12;
/// `aiscripts.2da` row 4: Support (`NPC_AISTYLE_PARTY_SUPPORT = 13` / `0x0d` -- `"Jedi Support"`
/// for Jedi / `"Grenadier"` for non-Jedi, the ONLY live support `AIState` preserved by
/// `CSWGuiScriptSelect` / `hud_callbacks::ai_state_fix` and retail `k_ai_master`).
pub const NPC_AISTYLE_PARTY_SUPPORT: u16 = 13;
/// Live KOTOR II `"Jedi Support"` party AI style (`13` / `0x0d`, `aiscripts.2da` row 4).
/// Note: NOT deprecated raw `4` (`GRENADE_THROWER`) or `5` (KOTOR I `JEDI_SUPPORT`), both of
/// which `CSWGuiScriptSelect` resets back to `9` (Aggressive).
pub const NPC_AISTYLE_JEDI_SUPPORT: u16 = NPC_AISTYLE_PARTY_SUPPORT;
/// Per-creature `SWVarTable` boolean (`0..160`, unused top slot; `0` `GLOBALVARS.res` slots)
/// latched to `1` when `SetNPCAIStyle` explicitly configures a creature's AI style, ensuring
/// even an explicit override back to `0` (`Default Attack`) is never clobbered on reload/join.
pub const LOCAL_BOOL_AI_STYLE_OVERRIDE: i32 = 159;

/// Retail `classes.2da` IDs used by the Entry #132 Force-caster default AI classifier.
pub const CLASS_JEDI_GUARDIAN: u8 = 3;
pub const CLASS_JEDI_CONSULAR: u8 = 4;
pub const CLASS_JEDI_SENTINEL: u8 = 5;
pub const CLASS_JEDI_WEAPONMASTER: u8 = 11;
pub const CLASS_JEDI_MASTER: u8 = 12;
pub const CLASS_JEDI_WATCHMAN: u8 = 13;
pub const CLASS_SITH_MARAUDER: u8 = 14;
pub const CLASS_SITH_LORD: u8 = 15;
pub const CLASS_SITH_ASSASSIN: u8 = 16;

/// Pure, engine-agnostic build snapshot for evaluating default Force-caster support AI
/// (Entry #132 / Entry #107 portable core, zero KOTOR II ResRefs or server borrows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForceCasterAiProfile {
    /// True for canonical Consular mentors (e.g. Kreia).
    pub is_canonical_consular: bool,
    /// `(class_id, class_level)` pairs across class slots (`(0xff, 0)` for empty).
    pub classes: [(u8, u8); 2],
    /// True when Undivided `Echo Manipulator` Force-caster archetype is active (`PR_UND_PRESTIGE == 3`).
    pub is_echo_manipulator: bool,
    /// True when Undivided `Echo Duelist` martial archetype is active (`PR_UND_PRESTIGE == 1`).
    pub is_echo_duelist: bool,
    /// Creature base attributes (`Str`, `Dex`, `Wis`, `Cha`).
    pub str_score: u8,
    pub dex_score: u8,
    pub wis_score: u8,
    pub cha_score: u8,
    /// Total known Force powers across all class slots.
    pub known_force_powers: u8,
}

/// Pure Entry #107 decision core: returns `true` when a companion/character build favors Force
/// casting and should default to `Jedi Support` (`NPC_AISTYLE_JEDI_SUPPORT = 13`) unless built
/// into a martial hybrid.
pub const fn should_default_to_jedi_support(p: &ForceCasterAiProfile) -> bool {
    if p.is_echo_duelist {
        return false;
    }
    let mut force_fav_levels: u16 = 0;
    let mut guardian_levels: u16 = 0;
    let mut has_martial_prestige = false;
    let mut has_hybrid_jedi = false;
    let mut i = 0;
    while i < p.classes.len() {
        let (cid, lvl) = p.classes[i];
        if lvl > 0 {
            match cid {
                CLASS_JEDI_CONSULAR | CLASS_JEDI_MASTER | CLASS_SITH_LORD => {
                    force_fav_levels += lvl as u16;
                }
                CLASS_JEDI_GUARDIAN => {
                    guardian_levels += lvl as u16;
                }
                CLASS_JEDI_WEAPONMASTER | CLASS_SITH_MARAUDER => {
                    has_martial_prestige = true;
                }
                CLASS_JEDI_SENTINEL | CLASS_JEDI_WATCHMAN | CLASS_SITH_ASSASSIN => {
                    has_hybrid_jedi = true;
                }
                _ => {}
            }
        }
        i += 1;
    }
    if has_martial_prestige {
        return false;
    }
    let martial_peak = if p.str_score >= p.dex_score { p.str_score } else { p.dex_score };
    let caster_peak = if p.wis_score >= p.cha_score { p.wis_score } else { p.cha_score };

    // Skip heavily martial STR/DEX weapon builds without Force-caster priority (preserves retail
    // Kreia STR 10 / DEX 16 / WIS 16 / CHA 12 and Consular-trained Disciple STR 14 / DEX 16 / CHA 14).
    if martial_peak >= 18 && martial_peak >= caster_peak.saturating_add(4) {
        return false;
    }
    // Skip Guardian-primary martial hybrids unless clearly pivoted into caster stats.
    if guardian_levels > 0
        && guardian_levels >= force_fav_levels
        && caster_peak < martial_peak.saturating_add(2)
    {
        return false;
    }
    if p.is_canonical_consular || force_fav_levels > 0 || p.is_echo_manipulator {
        return true;
    }
    has_hybrid_jedi
        && caster_peak >= 16
        && caster_peak >= martial_peak.saturating_add(4)
        && p.known_force_powers >= 6
}

/// Pure Entry #107 state-transition core: initializes unconfigured (`0`) or un-overridden
/// auto-default Aggressive (`9`, set by `CSWGuiScriptSelect`'s `ai_state_fix`) `AIState` to
/// [`NPC_AISTYLE_JEDI_SUPPORT`] (`13`) for eligible Force-caster builds while strictly
/// preserving any explicit player/script override (`explicit_override == true`) or other
/// non-default party AI styles (`11` Ranged, `12` Stationary, `13` Support, etc.).
pub const fn resolve_default_jedi_support_ai_style(
    current_ai_style: u16,
    explicit_override: bool,
    profile: &ForceCasterAiProfile,
) -> Option<u16> {
    if explicit_override
        || (current_ai_style != NPC_AISTYLE_UNCONFIGURED
            && current_ai_style != NPC_AISTYLE_PARTY_AGGRO)
    {
        return None;
    }
    if should_default_to_jedi_support(profile) {
        Some(NPC_AISTYLE_JEDI_SUPPORT)
    } else {
        None
    }
}

fn is_kreia_creature(c: &tsl_world::Creature, npc_slot: Option<i32>) -> bool {
    if npc_slot == Some(NPC_KREIA) {
        return true;
    }
    let tag = &c.object.tag;
    tag.eq_ignore_ascii_case(b"kreia")
        || tag.eq_ignore_ascii_case(b"p_kreia")
        || tag.len() >= 7 && tag[..7].eq_ignore_ascii_case(b"p_kreia")
}

/// Thin KOTOR II adapter building a [`ForceCasterAiProfile`] from a `tsl_world::Creature`.
pub fn force_caster_ai_profile_of(
    c: &tsl_world::Creature,
    npc_slot: Option<i32>,
    pr_und_prestige: u8,
) -> ForceCasterAiProfile {
    let rules = &c.stats.rules;
    let slots = (rules.class_count as usize).min(rules.classes.len());
    let mut classes = [(0xffu8, 0u8); 2];
    let mut known_force_powers: u8 = 0;
    for i in 0..slots {
        classes[i] = (rules.classes[i].class, rules.classes[i].level);
        known_force_powers = known_force_powers.saturating_add(rules.classes[i].known[0].len().min(u8::MAX as usize) as u8);
    }
    // `PR_UND_PRESTIGE` applies strictly to the Exile PC (`is_pc != 0`), never companions.
    let is_pc = c.stats.is_pc != 0;
    ForceCasterAiProfile {
        is_canonical_consular: is_kreia_creature(c, npc_slot),
        classes,
        is_echo_manipulator: is_pc && pr_und_prestige == 3,
        is_echo_duelist: is_pc && pr_und_prestige == 1,
        // `tsl_world::creature::ABILITIES` order: [Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5].
        str_score: c.stats.abilities[0],
        dex_score: c.stats.abilities[1],
        wis_score: c.stats.abilities[3],
        cha_score: c.stats.abilities[5],
        known_force_powers,
    }
}

/// Applies the Entry #132 default `Jedi Support` (`13`) AI style to `c` when unconfigured (`0`),
/// non-overridden, and Redeemed mode is active. Returns `true` if `c.stats.ai_state` changed.
pub fn apply_default_jedi_support_ai_to_creature(
    c: &mut tsl_world::Creature,
    vars: Option<&locals::Image>,
    npc_slot: Option<i32>,
    pr_und_prestige: u8,
    classic_vanilla_only: bool,
) -> bool {
    if classic_vanilla_only {
        return false;
    }
    let explicit_override = vars.is_some_and(|img| {
        locals::value(img, LOCAL_BOOL_AI_STYLE_OVERRIDE, globals::Kind::Boolean) != 0
    });
    let profile = force_caster_ai_profile_of(c, npc_slot, pr_und_prestige);
    if let Some(style) = resolve_default_jedi_support_ai_style(c.stats.ai_state, explicit_override, &profile) {
        c.stats.ai_state = style;
        true
    } else {
        false
    }
}

/// Latches per-creature `LOCAL_BOOL_AI_STYLE_OVERRIDE` (`159`, persisted in `SWVarTable` with `0`
/// `GLOBALVARS.res` slots) when `SetNPCAIStyle` explicitly sets a creature's AI style.
pub fn mark_explicit_ai_style_override(runner: &mut Runner, id: u32) {
    if runner.creature_of(id).is_some() {
        locals::set(
            &mut runner.server.state_mut(id).locals,
            LOCAL_BOOL_AI_STYLE_OVERRIDE,
            1,
            globals::Kind::Boolean,
        );
    }
}

pub(crate) fn undivided_prestige_global(server: &Server) -> u8 {
    globals::get_value_number(
        &server.globals,
        crate::undivided_prestige::GLOBAL_UND_PRESTIGE.as_bytes(),
    )
    .1
}

/// Live runner adapter: initializes unconfigured (`0`) `AIState` to `Jedi Support` (`13`) for a
/// party member or available companion (e.g. Kreia, Consular-trained Disciple, Jedi Master / Sith
/// Lord / Echo Manipulator), strictly skipping non-party NPCs, martial hybrids, classic vanilla
/// mode, and any explicit player/script override.
pub fn ensure_default_jedi_support_ai(runner: &mut Runner, id: u32) -> bool {
    if runner.server.classic_vanilla_only {
        return false;
    }
    let npc_slot = runner.server.party.npc_of_creature(id);
    let in_party = npc_slot.is_some()
        || runner.server.party.creatures.contains(&id)
        || runner.creature_of(id).is_some_and(|c| c.data.party_member != 0);
    if !in_party {
        return false;
    }
    let pr_und = undivided_prestige_global(&runner.server);
    let vars = runner.server.state(id).map(|s| s.locals);
    let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(id)))
    else {
        return false;
    };
    apply_default_jedi_support_ai_to_creature(&mut c.data, vars.as_ref(), npc_slot, pr_und, false)
}

/// Persistent `GLOBALVARS.res` number global (`<= 21` ASCII bytes) storing Kreia's cumulative
/// `sum(|delta|)` influence engagement (`0..=250`) so balanced/neutral players who both gain and
/// lose influence with Kreia still unlock her deeper connection dialogues.
pub const GLOBAL_KREIA_INF_ABS: &str = "PR_KREIA_INF_ABS";

const KREIA_INF_ABS_CAP: u8 = 250;

/// Computes Kreia's effective influence for `GetInfluence(6)` from her signed raw `PARTYTABLE.res`
/// value (`0..=100`, default `50`, or `-1` uninitialized) and cumulative `sum(|delta|)` engagement.
///
/// - Pure positive (`+10, +10, +10`): `raw = 80, abs = 30 -> 80` (exact vanilla)
/// - Pure negative (`-10, -10, -10`): `raw = 20, abs = 30 -> 20` (exact vanilla)
/// - Balanced neutral (`+10, -10, +10, -10`): `raw = 50, abs = 40 -> 90` (unlocks high-influence tiers!)
/// - Oscillating negative-leaning (`+10, -10, -8, +6, -8`): `raw = 40, abs = 42 -> 8` (unlocks low-influence tiers!)
pub fn effective_kreia_influence(raw: i32, abs_total: u8) -> i32 {
    if raw < 0 && abs_total == 0 {
        return raw;
    }
    let raw_clamped = if raw < 0 { 50 } else { raw.clamp(0, 100) };
    let engaged = i32::from(abs_total).max((raw_clamped - 50).abs());
    if raw_clamped >= 50 {
        (50 + engaged).min(100)
    } else {
        (50 - engaged).max(0)
    }
}

/// Accumulates `|delta|` into `PR_KREIA_INF_ABS` (`KIND_NUMBER`, `0..=250`) whenever Kreia's
/// influence changes. If `PR_KREIA_INF_ABS` is `0` on a pre-existing save whose raw influence
/// already diverged from `50`, seeds the baseline from `|prev_raw - 50|` so prior gains/losses
/// are credited cleanly without double-counting.
pub fn record_kreia_influence_delta(runner: &mut Runner, prev_raw: i32, delta: i32) {
    let mag = delta.unsigned_abs().min(u32::from(KREIA_INF_ABS_CAP)) as u8;
    if mag == 0 {
        return;
    }
    use tsl_nwscript::commands::globals;
    let bytes = GLOBAL_KREIA_INF_ABS.as_bytes();
    if globals::find(&runner.server.globals, bytes).is_none() {
        let _ = globals::add(&mut runner.server.globals, bytes, globals::KIND_NUMBER);
    }
    let cur = globals::get_value_number(&runner.server.globals, bytes).1;
    let prev_norm = if prev_raw < 0 { 50 } else { prev_raw.clamp(0, 100) };
    let base = if cur == 0 {
        (prev_norm - 50).unsigned_abs().min(u32::from(KREIA_INF_ABS_CAP)) as u8
    } else {
        cur
    };
    let next = base.saturating_add(mag).min(KREIA_INF_ABS_CAP);
    globals::set_value_number(&mut runner.server.globals, bytes, next);
}

/// Reads `GetInfluence(npc)` for scripts: returns `effective_kreia_influence` for Kreia (`npc == 6`)
/// in Redeemed mode while leaving all other companions (`npc != 6`) and classic vanilla untouched.
pub fn get_influence_value(runner: &Runner, npc: i32) -> i32 {
    let raw = usize::try_from(npc)
        .ok()
        .and_then(|i| runner.server.party.table.as_ref()?.influence.get(i).copied())
        .unwrap_or(0) as i32;
    if npc == NPC_KREIA && !runner.server.classic_vanilla_only {
        let abs_total = tsl_nwscript::commands::globals::get_value_number(
            &runner.server.globals,
            GLOBAL_KREIA_INF_ABS.as_bytes(),
        )
        .1;
        return effective_kreia_influence(raw, abs_total);
    }
    raw
}

/// Recomputes a party companion's Light/Dark alignment (`good_evil`, 0..=100) from the PC's
/// alignment and the companion's influence (50 = base alignment, 100 = mirrors PC, 0 = opposes PC).
pub fn refresh_companion_alignment(runner: &mut Runner, id: u32) {
    let Some(npc) = runner.server.party.npc_of_creature(id) else { return };
    // Kreia (NPC 6) stays locked to her scripted neutral alignment unless directly adjusted.
    if npc == 6 {
        return;
    }
    let pc = runner.server.party.creatures.first().copied().unwrap_or(OBJECT_INVALID);
    let Some(pc_align) = runner.creature_of(pc).map(|c| c.data.stats.good_evil as i32) else { return };
    let raw_inf = runner
        .server
        .party
        .table
        .as_ref()
        .and_then(|t| t.influence.get(npc as usize).copied())
        .unwrap_or(50);
    let inf = if raw_inf < 0 { 50 } else { raw_inf.clamp(0, 100) as i32 };
    let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) else {
        return;
    };
    let base = i32::from(c.data.stats.base_alignment).clamp(0, 100) as f32;
    let target = if inf >= 50 {
        let t = (inf - 50) as f32 / 50.0;
        base + (pc_align as f32 - base) * t
    } else {
        let t = (50 - inf) as f32 / 50.0;
        let opp = (100 - pc_align) as f32;
        base + (opp - base) * t
    };
    c.data.stats.good_evil = target.round().clamp(0.0, 100.0) as u16;
}

/// `with_world` for a caller with no script host: a script runs when the call is over under
/// `Lenient` so unmodelled calls do not abort party/level-up scripts mid-execution.
pub fn run<R>(runner: &mut Runner, f: impl FnOnce(&mut PartyWorld<'_>) -> R) -> R {
    let (out, scripts) = with_world(runner, f);
    let mut lenient = crate::script::Lenient::new(&runner.scripts.defs);
    for script in scripts {
        runner.run_script(script.as_bytes(), 0, &mut lenient);
    }
    out
}

/// : the party's experience.
pub fn give_xp(runner: &mut Runner, xp: i32, feedback: u32) -> Answer<()> {
    run(runner, |w| give_party_xp(w, xp, feedback))
}

/// A quest step's experience (AddJournalQuestEntry's, dialogue's journal update: the party's
/// experience with the feedback, then the GUI's notice 2): what `Party::journal_xp` holds that the
/// party hasn't been given yet, in order, each a non-zero amount. Without a party table the game
/// gives none (`GetPartyTable` is null).
pub fn give_journal_xp(runner: &mut Runner) {
    for xp in pending_quest_xp(runner) {
        let _ = run(runner, |w| quest_xp(w, xp));
    }
}

/// `give_journal_xp` for a script host: the scripts the experience's level up runs are nested in
/// the script that gave it, as the host's ExecuteScript runs one.
pub fn give_pending_quest_xp(host: &mut Host<'_>, vm: &mut Vm<'_>) {
    for xp in pending_quest_xp(host.runner) {
        let (_, scripts) = with_world(host.runner, |w| quest_xp(w, xp));
        for script in scripts {
            host.execute_script(&script, 0, 0, vm);
        }
    }
}

/// The amounts `Party::journal_xp` holds that the party hasn't been given, marked given. None
/// without a party table (`GetPartyTable` is null: AddJournalQuestEntry gives nothing).
fn pending_quest_xp(runner: &mut Runner) -> Vec<i32> {
    let p = &mut runner.server.party;
    let pending: Vec<i32> = p.journal_xp.get(p.journal_xp_given..).unwrap_or_default().to_vec();
    p.journal_xp_given += pending.len();
    if p.table.is_none() { Vec::new() } else { pending }
}

fn quest_xp<W: World + ?Sized>(w: &mut W, xp: i32) -> Answer<()> {
    give_party_xp(w, xp, 1)?;
    w.gui_notify(tsl_party::xp::NOTICE_XP, xp);
    Ok(())
}

// --- the creatures --------------------------------------------------------------------------

impl PartyWorld<'_> {
    fn data(&self, id: u32) -> Option<&tsl_world::Creature> {
        if let Some(l) = self.loose.get(&id) {
            return Some(&l.data);
        }
        self.runner.creature_of(id).map(|c| &c.data)
    }

    fn data_mut(&mut self, id: u32) -> Option<&mut tsl_world::Creature> {
        if let Some(l) = self.loose.get_mut(&id) {
            return Some(&mut l.data);
        }
        match self.runner.server.area.as_mut()?.objects.get_mut(&ObjectId(id)) {
            Some(Thing::Creature(c)) => Some(&mut c.data),
            _ => None,
        }
    }

    /// A creature in the area (not a loose one).
    fn in_area(&self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }

    /// tsl-rules' view of the area's creatures and the loose ones.
    fn view(&self) -> Option<RulesView<'_>> {
        let s = &self.runner.server;
        let tables = s.rules.rule_tables.as_ref()?;
        let mut creatures: Vec<&tsl_world::Creature> = match s.area.as_ref() {
            Some(a) => a.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None }).collect(),
            None => Vec::new(),
        };
        creatures.extend(self.loose.values().map(|l| &l.data));
        Some(RulesView::new(tables, creatures, crate::creature_stats::rules_server(self.runner)))
    }

    /// `f` on tsl-rules' view with the creature as the stats: Left without rule tables or for a
    /// creature the view doesn't hold.
    fn stats<T>(&self, id: u32, f: impl FnOnce(&RulesView<'_>, ObjectId) -> Answer<T>) -> Answer<T> {
        let v = self.view().ok_or(Left)?;
        v.creature(ObjectId(id)).ok_or(Left)?;
        f(&v, ObjectId(id))
    }

    /// A creature taken into the area for the length of `f` (for the code that finds creatures
    /// in the area only), as the game's object array holds a loaded creature before it is placed.
    fn within_area<T>(&mut self, id: u32, f: impl FnOnce(&mut Runner) -> T) -> T {
        let Some(l) = self.loose.remove(&id) else { return f(self.runner) };
        let s = &mut self.runner.server;
        let walker = crate::place::walker(&l.data, &s.rules);
        if let Some(area) = s.area.as_mut() {
            area.objects.insert(ObjectId(id), Thing::Creature(Box::new(crate::area::Creature { data: l.data.clone(), pathfind: walker })));
        }
        let out = f(self.runner);
        let s = &mut self.runner.server;
        let data = match s.area.as_mut().and_then(|a| a.objects.remove(&ObjectId(id))) {
            Some(Thing::Creature(c)) => c.data,
            _ => l.data,
        };
        self.loose.insert(id, Loose { data, vars: l.vars, ai_level: l.ai_level });
        out
    }

    fn set_level_of_ai(&mut self, id: u32, level: i32) {
        if let Some(l) = self.loose.get_mut(&id) {
            l.ai_level = Some(level as usize);
        } else if self.in_area(id) {
            self.runner.server.ai.set_level(id, level as usize);
        }
    }

    /// The creature's AI level as the sim keeps it.
    fn ai_level(&self, id: u32) -> Option<i32> {
        if let Some(l) = self.loose.get(&id) {
            return l.ai_level.map(|l| l as i32);
        }
        self.runner.server.ai.levels.get(&id).map(|&l| l as i32)
    }

    fn handler_field(&self, id: u32, field: (u16, u8)) -> u32 {
        self.runner.server.state(id).and_then(|s| s.handler_fields.get(&field).copied()).unwrap_or(0)
    }

    fn set_handler_field(&mut self, id: u32, field: (u16, u8), value: u32) {
        if self.in_area(id) {
            self.runner.server.state_mut(id).handler_fields.insert(field, value);
        }
    }

    /// The twoda `table` as the standalone code reads it: the game's resource of that name.
    fn twoda(&self, table: TwoDa) -> Option<tsl_world::c2da::C2da> {
        let name = match table {
            TwoDa::Plot => "plot",
            TwoDa::Npc => "npc",
        };
        let bytes = self.runner.server.resman.read(name, tsl_formats::ResType(2017)).ok().flatten()?;
        tsl_world::c2da::C2da::load(&bytes).ok()
    }

    /// The creature as a file the game writes, kept for the next load: the data and its variables.
    fn written(&self, id: u32) -> Option<(tsl_world::Creature, Option<locals::Image>)> {
        if let Some(l) = self.loose.get(&id) {
            return Some((l.data.clone(), l.vars));
        }
        let c = self.runner.creature_of(id)?;
        Some((c.data.clone(), self.runner.server.state(id).map(|s| s.locals)))
    }

    /// Applies Entry #132 default `Jedi Support` (`13`) AI style to a loose or in-area companion
    /// when its `AIState` is still unconfigured (`0`) and not explicitly overridden.
    fn apply_default_jedi_support_to_id(&mut self, id: u32, npc_slot: Option<i32>) {
        let classic = self.runner.server.classic_vanilla_only;
        if classic {
            return;
        }
        let pr_und = undivided_prestige_global(&self.runner.server);
        if let Some(l) = self.loose.get_mut(&id) {
            let _ = apply_default_jedi_support_ai_to_creature(
                &mut l.data,
                l.vars.as_ref(),
                npc_slot,
                pr_und,
                false,
            );
            return;
        }
        let vars = self.runner.server.state(id).map(|s| s.locals);
        if let Some(Thing::Creature(c)) = self
            .runner
            .server
            .area
            .as_mut()
            .and_then(|a| a.objects.get_mut(&ObjectId(id)))
        {
            let _ = apply_default_jedi_support_ai_to_creature(
                &mut c.data,
                vars.as_ref(),
                npc_slot,
                pr_und,
                false,
            );
        }
    }

    /// A new creature: held aside until it is put into the area; its id.
    fn hold(&mut self, c: tsl_world::Creature, vars: Option<locals::Image>) -> u32 {
        let id = c.object.id.0;
        self.loose.insert(id, Loose { data: c, vars, ai_level: None });
        id
    }
}

impl Table for PartyWorld<'_> {
    fn max_members(&self) -> i32 {
        self.layout
    }

    fn table_read(&self, at: usize, width: Width) -> u32 {
        self.table.table_read(at, width)
    }

    fn table_write(&mut self, at: usize, width: Width, value: u32) {
        self.table.table_write(at, width, value)
    }
}

impl PartyWorld<'_> {
    /// ComputeSafeLocation: `out` starts as the position (the function copies it first), then the
    /// walkmesh's answer when it has one.
    fn safe(&mut self, position: Vec3, radius: f32, id: u32, line: bool, out: &mut Vec3) -> Answer<()> {
        let s = &self.runner.server;
        let area = s.area.as_ref().ok_or(Left)?;
        let data = self.data(id).ok_or(Left)?;
        let walker = crate::place::walker(data, &s.rules);
        *out = position;
        if let Ok(Some(at)) = area.compute_safe_location(position, radius, &walker, line) {
            *out = at;
        }
        Ok(())
    }
}

impl World for PartyWorld<'_> {
    // --- objects ---------------------------------------------------------------------------

    fn creature_exists(&self, id: u32) -> bool {
        id != OBJECT_INVALID && self.data(id).is_some()
    }

    /// The client has a creature for every creature of the area once its party exists.
    fn client_creature_exists(&self, id: u32) -> bool {
        self.in_area(id) && !self.runner.server.party.client_slots.is_empty()
    }

    /// `GetPlayerCreatureId` is the game object of the player (CSWSPlayer::GetGameObject, +4): the
    /// creature the player controls (CSWParty::SetLeader's SetGameObject), not the party's first.
    fn player_creature(&self) -> u32 {
        self.runner.server.party.controlled_creature()
    }

    /// `GetClientObjectByObjectId` matches the id against the player's game object: only the
    /// controlled creature is a player's.
    fn player_of(&self, id: u32) -> Option<u32> {
        let controlled = self.runner.server.party.controlled_creature();
        (id != OBJECT_INVALID && controlled == id).then_some(controlled)
    }

    fn first_player_object(&self) -> Answer<u32> {
        Ok(self.runner.server.party.controlled_creature())
    }

    // --- a creature's fields ----------------------------------------------------------------

    fn stealth_mode(&self, id: u32) -> u8 {
        self.runner.server.state(id).map_or(0, |s| s.perception.stealth_mode)
    }

    fn assigned_puppet(&self, id: u32) -> i32 {
        self.data(id).map_or(-1, |c| c.assigned_pup as i32)
    }

    fn set_assigned_puppet(&mut self, id: u32, puppet: i32) {
        if let Some(c) = self.data_mut(id) {
            c.assigned_pup = puppet as u32;
        }
    }

    fn player_created(&self, id: u32) -> u32 {
        self.data(id).map_or(0, |c| c.player_created)
    }

    fn joining_xp(&self, id: u32) -> u32 {
        self.data(id).map_or(0, |c| c.joining_xp)
    }

    fn set_joining_xp(&mut self, id: u32, xp: u32) {
        if let Some(c) = self.data_mut(id) {
            c.joining_xp = xp;
        }
    }

    /// : the flag SetInParty keeps (a creature of the party's lists has it as well).
    fn party_member(&self, id: u32) -> u32 {
        match self.data(id) {
            Some(c) if c.party_member != 0 => c.party_member,
            Some(_) => self.runner.server.party.creatures.contains(&id) as u32,
            None => 0,
        }
    }

    fn tag(&self, id: u32) -> Vec<u8> {
        self.data(id).map(|c| c.object.tag.clone()).unwrap_or_default()
    }

    fn position(&self, id: u32) -> Vec3 {
        self.data(id).map_or([0.0; 3], |c| c.object.position())
    }

    fn orientation(&self, id: u32) -> Vec3 {
        self.data(id).map_or([0.0; 3], |c| c.object.orientation())
    }

    fn current_hit_points(&self, id: u32) -> Answer<i16> {
        let c = self.data(id).ok_or(Left)?;
        Ok((c.object.current_hp as u16).wrapping_add(c.object.bonus_hp as u16) as i16)
    }

    // --- the party's creatures (calls) -------------------------------------------------------

    /// `CSWCCreature::SetInParty`: the client's slot (AddCharacter / RemoveCharacter), once the
    /// client's party exists.
    fn client_set_in_party(&mut self, id: u32, flag: u32) {
        if self.runner.server.party.client_slots.is_empty() {
            return;
        }
        if flag != 0 {
            self.runner.client_add(id);
        } else {
            self.runner.server.party.remove_character(id);
        }
    }

    /// `CSWSCreature::SetInParty(flag, 1)`: and the AI level (4, or 2 when it leaves).
    fn set_in_party(&mut self, id: u32, flag: u32) {
        if let Some(c) = self.data_mut(id) {
            c.party_member = flag;
        }
        if flag != 0 {
            let npc_slot = match ptable::npc_of(&self.table, id) {
                n if n >= 0 => Some(n),
                _ => self.runner.server.party.npc_of_creature(id),
            };
            self.apply_default_jedi_support_to_id(id, npc_slot);
        }
        self.runner.steered_gen = self.runner.steered_gen.wrapping_add(1);
        let level = if flag != 0 { 4 } else { 2 };
        if self.ai_level(id) != Some(level) && (flag != 0 || self.ai_level(id).is_some()) {
            self.set_level_of_ai(id, level);
        }
    }

    /// The client creature's : the sim has no client creatures.
    fn client_puppet_in_party(&mut self, _id: u32) {}

    fn set_puppet_in_party(&mut self, id: u32, flag: u32) {
        self.set_handler_field(id, PUPPET_FLAG, flag);
        let level = if flag != 0 { 4 } else { 2 };
        if self.ai_level(id) != Some(level) {
            self.set_level_of_ai(id, level);
        }
    }

    /// `CSWPartyTable::TransferInventory` through tsl-items over the sim's repositories. The
    /// items world takes an item into a list from where it is held aside or lies on the floor, not
    /// out of another list: the creature's own items are held aside as copies for the call (their
    /// ids are the same), the party's list takes them and the creature's list is emptied.
    fn transfer_inventory(&mut self, id: u32) {
        let done = self.within_area(id, |runner| {
            let Some(copies) = runner.creature_of(id).map(|c| c.data.inventory.clone()) else { return false };
            let mut items = crate::items::SimItems::new(runner);
            for item in copies {
                items.adopt(item);
            }
            tsl_items::party::transfer_inventory(&mut items, id).is_ok()
        });
        if !done {
            self.not_modelled("TransferInventory of a creature the items world doesn't hold");
        }
    }

    fn force_equip_clothing(&mut self, _id: u32) {
        self.not_modelled("CSWSCreature::ForceEquipClothing");
    }

    fn update_alignment(&mut self, id: u32) {
        refresh_companion_alignment(self.runner, id);
    }

    fn remove_effects(&mut self, _id: u32) {
        self.not_modelled("(effects removed)");
    }

    /// : the NPC's creature written to GAMEINPROGRESS:AVAILNPC<npc>.
    fn save_npc(&mut self, npc: i32) {
        let id = dword(&self.table, element(at::NPC_OBJECTS, npc));
        if let Some(file) = self.written(id) {
            self.runner.server.party.npc_saved.insert(npc, file);
        }
    }

    fn save_puppet(&mut self, puppet: i32) {
        let id = dword(&self.table, element(at::PUPPET_OBJECTS, puppet));
        if let Some(file) = self.written(id) {
            self.runner.server.party.puppet_saved.insert(puppet, file);
        }
    }

    fn save_npc_file(&mut self, npc: i32, id: u32) -> Answer<u32> {
        self.apply_default_jedi_support_to_id(id, Some(npc));
        let file = self.written(id).ok_or(Left)?;
        self.runner.server.party.npc_saved.insert(npc, file);
        Ok(1)
    }

    fn save_puppet_file(&mut self, puppet: i32, id: u32) -> Answer<u32> {
        let file = self.written(id).ok_or(Left)?;
        self.runner.server.party.puppet_saved.insert(puppet, file);
        Ok(1)
    }

    fn load_npc_creature(&mut self, npc: i32) -> Answer<Option<u32>> {
        let pr_und = undivided_prestige_global(&self.runner.server);
        let classic = self.runner.server.classic_vanilla_only;
        Ok(self.runner.server.load_npc_creature(npc).map(|(mut c, vars)| {
            let _ = apply_default_jedi_support_ai_to_creature(
                &mut c,
                vars.as_ref(),
                Some(npc),
                pr_und,
                classic,
            );
            self.hold(c, vars)
        }))
    }

    fn load_puppet_creature(&mut self, puppet: i32) -> Answer<Option<u32>> {
        Ok(self.runner.server.load_puppet_creature(puppet).map(|(c, vars)| self.hold(c, vars)))
    }

    /// A new CSWSCreature from a template as CreateObject makes one (its id, then its items'; a
    /// template that isn't there loses the id too).
    fn load_template_creature(&mut self, resref: &[u8]) -> Answer<Option<u32>> {
        let mut name = [0u8; 16];
        for (slot, &c) in name.iter_mut().zip(resref) {
            *slot = c.to_ascii_lowercase();
        }
        let level = crate::creature_stats::rules_server(self.runner).pc_level;
        self.runner.server.rules.pc_level = level;
        self.runner.server.sync_effect_counter();
        let s = &mut self.runner.server;
        let talk = s.talk_table();
        let talk_ref: &dyn tsl_world::loc::Talk = match &talk {
            Some(t) => &**t,
            None => &tsl_world::NoTalk,
        };
        let (made, _constructed) = tsl_world::git::create_creature(&name, &mut s.ids, &s.resman, talk_ref, &s.rules);
        s.sync_effect_counter();
        Ok(made.map(|c| self.hold(c, None)))
    }

    /// The creature's deleting destructor: a loose one is dropped, one in the area leaves it with
    /// its items (as the party's own deletions do).
    fn delete_creature(&mut self, id: u32) {
        if self.loose.remove(&id).is_some() {
            return;
        }
        if self.in_area(id) {
            self.runner.delete_party_creature(id);
        }
    }

    /// The GAMEINPROGRESS: resource directory is the game's own.
    fn game_in_progress_directory(&mut self, _add: bool) {}

    /// Vanilla -> `CSWSObject::` (`Fade::F230`): marks the switched-out
    /// creature hidden on deletion so the client hides it immediately without a 2 s walking ghost (R2-32).
    fn fade_out(&mut self, id: u32) {
        crate::client_update::set_fade(self.runner, id, tsl_objects::object::Fade::F230, 1);
        crate::client_update::set_fade(self.runner, id, tsl_objects::object::Fade::Out, 1);
    }

    fn future_leader(&self) -> u32 {
        OBJECT_INVALID
    }

    fn clear_future_leader(&mut self) {}

    fn join_player_faction(&mut self, id: u32) {
        let pc = self.player_creature();
        let Some(faction) = self.data(pc).map(|c| c.stats.faction) else { return };
        // The list is the player's faction 0 and the NPC factions 1..=count.
        if i32::try_from(faction).map_or(true, |f| !(0..=self.runner.server.factions.count).contains(&f)) {
            let line = format!(
                "no join into the player's faction: the player {} is in faction {faction:#x}, which CFactionManager::GetFaction has no object for, so AddMember is not called and {} keeps its own faction",
                crate::action_log::who(self.runner, pc),
                crate::action_log::who(self.runner, id)
            );
            crate::action_log::note(self.runner, line);
            return;
        }
        if let Some(c) = self.data_mut(id) {
            c.stats.faction = faction;
        }
    }

    /// The puppets' faction, 0x17.
    fn join_puppet_faction(&mut self, id: u32) {
        if let Some(c) = self.data_mut(id) {
            c.stats.faction = 0x17;
        }
    }

    fn load_from_save_game(&self) -> bool {
        self.runner.server.load_from_save
    }

    /// CreateParty's inventory: not run by the sim's own party loading.
    fn load_party_inventory(&mut self) -> Answer<()> {
        Err(Left)
    }

    fn fill_pc_name(&mut self, _pc: u32) {}

    /// `CSWSObject::ClearAllActions(1)` with at 1 around it.
    fn clear_all_actions(&mut self, id: u32) {
        if !self.in_area(id) {
            return;
        }
        let was = self.runner.server.state(id).is_none_or(|s| s.commandable);
        self.runner.server.state_mut(id).commandable = true;
        self.runner.clear_all_actions(id, true);
        self.runner.server.state_mut(id).commandable = was;
    }

    fn module_area(&self) -> Option<u32> {
        self.runner.server.area.as_ref().map(|_| self.runner.server.area_id())
    }

    /// `CSWSArea::GetRoom(position, 0, 0)` isn't null.
    fn in_room(&self, _area: u32, position: Vec3) -> Answer<bool> {
        let area = self.runner.server.area.as_ref().ok_or(Left)?;
        Ok(tsl_walkmesh::compute_height(&area.walkmesh, position, true, None).is_ok_and(|(_, found)| found.room.is_some()))
    }

    fn area_safe_location(&mut self, _area: u32, position: Vec3, radius: f32, id: u32, out: &mut Vec3) -> Answer<()> {
        self.safe(position, radius, id, true, out)
    }

    /// `CServerExoApp::ComputeSafeLocation(position, radius, id, 0, out)`: no line test.
    fn safe_location(&mut self, position: Vec3, radius: f32, id: u32, out: &mut Vec3) -> Answer<()> {
        self.safe(position, radius, id, false, out)
    }

    /// : the creature into the area there (a loose one is
    /// registered with the module: its tags, its state, the AI list and the area's list).
    fn add_to_area(&mut self, id: u32, _area: u32, position: Vec3) {
        let bits = position.map(f32::to_bits);
        if let Some(mut l) = self.loose.remove(&id) {
            l.data.object.set_position(bits, false);
            self.runner.server.register_creature(l.data, l.vars);
            if let Some(level) = l.ai_level {
                self.runner.server.ai.set_level(id, level);
            }
            return;
        }
        if let Some(area) = self.runner.server.area.as_mut() {
            area.set_position(ObjectId(id), bits, true);
        }
    }

    fn set_orientation(&mut self, id: u32, orientation: Vec3) {
        if let Some(c) = self.data_mut(id) {
            c.object.set_orientation(orientation.map(f32::to_bits));
        }
    }

    fn set_position(&mut self, id: u32, position: Vec3) {
        let bits = position.map(f32::to_bits);
        if let Some(l) = self.loose.get_mut(&id) {
            l.data.object.set_position(bits, false);
        } else if let Some(area) = self.runner.server.area.as_mut() {
            area.set_position(ObjectId(id), bits, true);
        }
    }

    /// TempDeathUpdate's get-up: `new CGameEffect(1)` of type 4 with its subtype's duration
    /// bits cleared (instant), no integer (the constructor's eight are zero: the hit points come back as 1
    /// "integer 0 below 1"), no creator, ApplyEffect(effect, 0, 0): tsl-rules' standalone resurrection through the combat view, which
    /// clears the actions, puts the ambient state back and the AI state mask on.
    fn apply_resurrection(&mut self, id: u32) {
        if self.runner.creature_of(id).is_none() {
            return;
        }
        let applied = crate::combat::with_view(self.runner, &mut Quiet, |v| -> tsl_rules::Answer<()> {
            let mut effect = tsl_combat::NewEffect::new(tsl_nwscript::commands::conversation::REVIVE_EFFECT, OBJECT_INVALID);
            effect.flags = 0;
            let effect = v.build_effect(effect)?;
            let handle = v.add_loose(effect);
            tsl_rules::effect_list::apply_effect(v, ObjectId(id), handle, 0, 0).map(|_| ())
        });
        if !matches!(applied, Some(Ok(()))) {
            self.not_modelled("a resurrection effect on a creature at 0 hit points");
        }
    }

    fn set_raised(&mut self, id: u32) {
        self.set_handler_field(id, RAISED_FLAG, 1);
        // TempDeathUpdate's `local_2c[0x3d] = 1`: the creature's raiseable flag, which the resurrection reads.
        if let Some(c) = self.data_mut(id) {
            c.is_raiseable = 1;
        }
    }

    fn set_ai_level(&mut self, id: u32, level: i32) {
        self.set_level_of_ai(id, level);
    }

    /// `CSWSCreatureStats::SetMovementRate(rate)` (tsl-world's, over the sim's tables).
    fn set_movement_rate(&mut self, id: u32, rate: i32) {
        let s = &mut self.runner.server;
        if let Some(l) = self.loose.get_mut(&id) {
            l.data.set_movement_rate(rate as u32, &s.rules);
        } else if let Some(Thing::Creature(c)) = s.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            c.data.set_movement_rate(rate as u32, &s.rules);
        }
    }

    /// Disables active stealth mode on party member `id` when leaving Solo Mode (`SetSoloMode(0, 1)`).
    fn stealth_off(&mut self, id: u32, _param: u32) {
        self.runner.set_stealth_mode(id, false, 0);
    }

    fn follow_state_changed(&mut self) {}

    fn achievement(&mut self, n: i32) {
        self.call(Call::Achievement(n));
    }

    // --- SwitchPlayerCharacter -----------------------------------------------------------------

    fn set_is_pc(&mut self, id: u32, value: u32) {
        if let Some(c) = self.data_mut(id) {
            c.stats.is_pc = value;
        }
    }

    /// : the sim reads it as the stats' IsPC (perception.rs, creature_events.rs), which
    /// `set_is_pc` keeps; SwitchPlayerCharacter writes both with the same value.
    fn set_player_controlled(&mut self, _id: u32, _value: u32) {}

    /// `new CSWSCreature(OBJECT_INVALID, 0)`: the next object id, held aside empty until a
    /// template loads into it.
    fn new_creature(&mut self) -> Answer<u32> {
        let id = self.runner.server.ids.allocate(false).0;
        Ok(self.hold(tsl_world::Creature::new(ObjectId(id)), None))
    }

    /// `LoadFromTemplate("PC")` with GAMEINPROGRESS: added finds the file SwitchPlayerCharacter
    /// wrote (`Party::pc_saved`); its items take the next ids. No other template is asked for.
    fn load_creature_template(&mut self, id: u32, resref: &[u8]) -> Answer<bool> {
        if !resref.eq_ignore_ascii_case(tsl_party::switch::PC_TEMPLATE) {
            return Ok(false);
        }
        // The file the switch wrote in this game, else the one the save the game stands on holds (a load empties
        // GAMEINPROGRESS and extracts SAVEGAME.sav into it), as an NPC's availnpcN (`load_npc_creature`).
        // The file is read as the engine reads it (`Server::pc_from_file`), not the creature as it stood at the first switch: what
        // SaveCreature wrote with at -1 and LoadFromTemplate reads with at the NPC differ in the current points.
        let written = self.runner.server.party.pc_saved.as_deref().map(|pc| self.runner.server.pc_file_bytes(pc, None));
        let (mut c, vars) = match written {
            Some(bytes) => match self.runner.server.pc_from_file(&bytes) {
                Some(file) => file,
                None => {
                    crate::party::note(self.runner, "GAMEINPROGRESS:PC as the switch wrote it did not load: the switch back is refused".to_string());
                    return Ok(false);
                }
            },
            None => match self.runner.server.saved_pc() {
                Some(file) => {
                    crate::party::note(self.runner, "GAMEINPROGRESS:PC is read from the save the game stands on (its pc.utc): no switch of this game wrote one".to_string());
                    file
                }
                None => return Ok(false),
            },
        };
        c.object.id = ObjectId(id);
        self.hold(c, vars);
        Ok(true)
    }

    /// GAMEINPROGRESS:PC: the creature and its variables, as `Party::pc_saved`.
    fn save_pc_file(&mut self, id: u32) -> Answer<bool> {
        let file = self.written(id).ok_or(Left)?;
        self.runner.server.party.pc_saved = Some(Box::new(file));
        Ok(true)
    }

    fn clear_client_party(&mut self) {
        self.runner.server.party.client_slots.clear();
    }

    /// : the party's repository (1) for a party member asked with `party`, else the
    /// creature's own (2); the in-game GUI's answers -1 here (no screen open).
    fn item_repository(&self, id: u32, party: u32) -> Answer<u32> {
        Ok(if self.party_member(id) != 0 && party != 0 { 1 } else { 2 })
    }

    fn repository_count(&self, repository: u32) -> u32 {
        match repository {
            1 => self.runner.server.party.items.len() as u32,
            _ => 0,
        }
    }

    fn party_item(&self, index: u32) -> Answer<u32> {
        Ok(self.runner.server.party.items.get(index as usize).map_or(INVALID, |i| i.object.id.0))
    }

    /// `CSWSItem::SetPossessor(new, 0, 0, invalid)` on an item of the party's
    /// repository: the field GetItemPossessor and the item's DestroyObject read (a destroyed item
    /// is taken out of the creature that possesses it), so it names the new player's creature and
    /// not the one it had before (a module's creature that is gone).
    fn set_item_possessor(&mut self, item: u32, possessor: u32) {
        if let Some(i) = self.runner.server.party.items.iter_mut().find(|i| i.object.id.0 == item) {
            i.possessor = ObjectId(possessor);
        }
    }

    /// : as the spawns' (1, 0) for a creature not in the area.
    fn add_to_area_plain(&mut self, id: u32, area: u32, position: Vec3) {
        self.add_to_area(id, area, position);
    }

    fn set_first_player_object(&mut self, id: u32) {
        self.runner.server.party.controlled = Some(id);
    }

    /// `CSWSPlayer::SetGameObject`: the player controls the creature (GetFirstPC
    /// GetPlayerCreatureId), which heads the sim's party lists (its NPC number from the table's
    /// creatures, -1 for none); the client is told and its party takes it.
    fn set_player_game_object(&mut self, id: u32) {
        let npc = ptable::npc_of(&self.table, id);
        let p = &mut self.runner.server.party;
        let changed = p.controlled_creature() != id || p.creatures.first() != Some(&id);
        p.controlled = Some(id);
        if let Some(i) = p.creatures.iter().position(|&c| c == id) {
            p.creatures.remove(i);
            p.npcs.remove(i);
        }
        p.creatures.insert(0, id);
        p.npcs.insert(0, npc);
        p.npc_objects.retain(|_, &mut o| o != id);
        if changed && p.client_ready {
            self.runner.client_add(id);
        }
    }

    // --- the rules ----------------------------------------------------------------------------

    fn twoda_present(&self, table: TwoDa) -> bool {
        self.twoda(table).is_some()
    }

    fn twoda_int(&self, table: TwoDa, row: Row, column: &str, value: &mut i32) -> Answer<bool> {
        let t = self.twoda(table).ok_or(Left)?;
        let row = match row {
            Row::Index(i) => i,
            // C2DA::GetRowIndex: -1 for a label that isn't there (the default is read).
            Row::Label(label) => t.row_by_label(label).unwrap_or(-1),
        };
        let (v, found) = t.int_entry(row, column.as_bytes());
        if let Some(v) = v {
            *value = v;
        }
        Ok(found)
    }

    fn class_count(&self, id: u32) -> u8 {
        self.stats(id, |v, s| Ok(v.class_count(s))).unwrap_or(0)
    }

    fn class_at(&self, id: u32, slot: u8) -> u8 {
        self.stats(id, |v, s| Ok(v.slot_class(s, slot))).unwrap_or(0)
    }

    fn class_level(&self, id: u32, slot: u8) -> u8 {
        self.stats(id, |v, s| Ok(if slot >= v.class_count(s) { 0 } else { v.slot_level(s, slot) })).unwrap_or(0)
    }

    /// The race's Favored class (racialtypes.2da), 0xff for none.
    fn favoured_class(&self, id: u32) -> Answer<u8> {
        let v = self.view().ok_or(Left)?;
        v.creature(ObjectId(id)).ok_or(Left)?;
        let race = v.race(ObjectId(id));
        let tables = self.runner.server.rules.rule_tables.as_ref().ok_or(Left)?;
        tables.races.get(race as usize).map(|r| r.favored).ok_or(Left)
    }

    fn experience(&self, id: u32) -> u32 {
        self.data(id).map_or(0, |c| c.stats.experience)
    }

    fn set_experience_field(&mut self, id: u32, xp: u32) {
        if let Some(c) = self.data_mut(id) {
            c.stats.experience = xp;
        }
    }

    fn level(&self, id: u32) -> Answer<u8> {
        self.stats(id, |v, s| tsl_rules::stats::level(v, s, false))
    }

    fn can_level_up(&self, id: u32) -> Answer<bool> {
        self.stats(id, |v, s| tsl_rules::creature::can_level_up(v, s))
    }

    fn has_feat(&self, id: u32, feat: u16) -> Answer<bool> {
        self.stats(id, |v, s| Ok(tsl_rules::stats::has_feat(v, s, feat)))
    }

    fn experience_level(&self, id: u32) -> Answer<u8> {
        self.stats(id, |v, s| tsl_rules::creature::experience_level(v, s))
    }

    fn experience_for_level(&self, level: u8) -> Answer<u32> {
        let v = self.view().ok_or(Left)?;
        Tables::experience_for_level(&v, level)
    }

    /// CServerExoApp::GetServerInfo : not kept by the sim.
    fn level_floor(&self) -> Answer<i32> {
        Err(Left)
    }

    fn level_stats_count(&self, id: u32) -> i32 {
        self.stats(id, |v, s| Ok(v.level_record_count(s))).unwrap_or(0)
    }

    fn level_stats_present(&self, id: u32, index: i32) -> Answer<bool> {
        self.stats(id, |v, s| Ok(usize::try_from(index).ok().is_some_and(|i| v.level_record(s, i).is_some())))
    }

    /// A level taken from the stats' list rewrites the stats: not modelled.
    fn level_up_from_list(&mut self, _id: u32, _index: i32) -> Answer<()> {
        Err(Left)
    }

    fn level_down(&mut self, _id: u32, _level: u8) -> Answer<()> {
        Err(Left)
    }

    /// through tsl-sim's level up.
    fn auto_level_up(&mut self, id: u32) -> Answer<()> {
        let report = crate::levelup::auto(self.runner, id, true).ok_or(Left)??;
        for message in report.feedback {
            self.call(Call::Feedback { creature: id, message, integer: None });
        }
        Ok(())
    }

    fn auto_level_option(&self) -> bool {
        self.runner.server.party.auto_level_up
    }

    // --- messages, globals, scripts ------------------------------------------------------------

    fn feedback(&mut self, id: u32, message: u32, integer: Option<i32>) {
        self.call(Call::Feedback { creature: id, message, integer });
    }

    fn gui_notify(&mut self, kind: u32, value: i32) {
        self.runner.server.summary_events.push((kind as u8, value as u32));
        self.call(Call::Notice { kind, value });
    }

    /// The in-game GUI's (a conversation is active, R2-23).
    fn gui_busy(&self) -> Answer<bool> {
        Ok(self.runner.server.dialogue.gui_state != 0)
    }

    fn global_number(&self, name: &str) -> u8 {
        globals::name_arg(name).map_or(0, |n| self.runner.server.globals.get(&n, globals::Kind::Number) as u8)
    }

    fn set_global_number(&mut self, name: &str, value: u8) {
        if let Some(n) = globals::name_arg(name) {
            self.runner.server.globals.set(&n, globals::Kind::Number, value as i8 as i32);
        }
    }

    /// `CVirtualMachine::RunScript(name, 0, 0)`: after the call, by the caller.
    fn run_script(&mut self, name: &str) -> Answer<()> {
        self.scripts.push(name.to_string());
        self.call(Call::Script(name.to_string()));
        Ok(())
    }

    // --- the party's temporary death (`TempDeath`, run by `temp_death_update`) ----------------------

    fn game_over(&self) -> bool {
        self.runner.server.temp_death.game_over
    }

    fn area_not_ready(&self) -> bool {
        self.runner.server.temp_death.area_not_ready
    }

    fn gui_modal_count(&self) -> i32 {
        self.runner.server.temp_death.modal
    }

    fn timer_ms(&mut self) -> u32 {
        (self.runner.server.temp_death.timer_us / 1000) as u32
    }

    fn death_clock(&self, index: usize) -> u32 {
        self.runner.server.temp_death.clocks.get(index).copied().unwrap_or(0)
    }

    fn set_death_clock(&mut self, index: usize, value: u32) {
        if let Some(c) = self.runner.server.temp_death.clocks.get_mut(index) {
            *c = value;
        }
    }

    fn party_count(&self) -> i32 {
        self.runner.server.party.client_slots.len() as i32
    }

    fn party_character(&self, slot: i32) -> Character {
        match usize::try_from(slot).ok().and_then(|i| self.runner.server.party.client_slots.get(i)) {
            Some(&id) => Character::Server(id),
            None => Character::None,
        }
    }

    /// The client party's follow point of the slot (CSWParty + 0x4c + slot * 0x88, `layout::FOLLOW_POINT`): where TempDeathUpdate
    /// brings a member more than 40 m from the leader. A party the follow movement keeps no image of (it is off: the sim's
    /// members stand where they are) answers the member's own place, so nothing is moved to a place nobody computed.
    fn follow_position(&self, slot: i32) -> Vec3 {
        let own = || usize::try_from(slot).ok().and_then(|i| self.runner.server.party.client_slots.get(i)).map_or([0.0; 3], |&id| self.position(id));
        let Some(image) = self.runner.server.party.client_follow.image.as_ref() else { return own() };
        if !(0..client_layout::SLOTS).contains(&slot) {
            return own();
        }
        let at = client_layout::slot(slot, client_layout::FOLLOW_POINT);
        [0, 4, 8].map(|k| f32::from_bits(image.read(at + k)))
    }

    fn area_of(&self, id: u32) -> Option<u32> {
        self.in_area(id).then(|| self.runner.server.area_id())
    }

    /// CSWSArea::GetFirstObjectInArea / GetNextObjectInArea: the area's list, in its order.
    fn area_objects(&self, _area: u32) -> Answer<Vec<u32>> {
        let area = self.runner.server.area.as_ref().ok_or(Left)?;
        Ok(area.list.iter().map(|id| id.0).collect())
    }

    fn is_creature(&self, id: u32) -> bool {
        self.data(id).is_some()
    }

    /// CSWSObject::GetReputation on `id` with the member's id: the sim's
    /// reputation of the one toward the other (the factions' matrix; party members like each other fully).
    fn reputation(&self, id: u32, of: u32) -> Answer<i32> {
        self.runner.reputation(id, of).ok_or(Left)
    }

    /// : a seen (bit 0) party member in the creature's visible list, tsl_actions::heartbeat::
    /// party_member_listed over the sim's perception list (perception.rs keeps it for every creature the sim updates).
    fn sees_party_member(&self, id: u32) -> Answer<bool> {
        let entries: Vec<(u32, u8)> = self.runner.server.state(id).map(|s| s.perception.visible.iter().map(|e| (e.id, e.flags)).collect()).unwrap_or_default();
        let listed = tsl_actions::heartbeat::party_member_listed(&entries, entries.len() as i32, |other| self.data(other).map(|c| self.party_member(other) != 0 || c.party_member != 0));
        Ok(listed == 1)
    }

    fn game_over_now(&mut self) {
        self.runner.server.temp_death.game_overs += 1;
    }
}

/// the engine reads the client in the server's own main loop; the simulation has no client of its own, so the update runs
/// only while a viewer plays the client (`enabled`, set by redemption `--play`), which answers the client's questions
/// and takes the game overs. The recorded tours and the replays have no client and run none of it.
#[derive(Clone, Debug, Default)]
pub struct TempDeath {
    pub enabled: bool,
    pub clocks: [u32; 3],
    /// Microseconds of the frames run since the update was enabled (MainLoop's frame times).
    pub timer_us: u64,
    pub game_over: bool,
    pub area_not_ready: bool,
    pub modal: i32,
    /// calls since the viewer last took them.
    pub game_overs: u32,
    /// The last run's outcome, and whether it gave up (a part not modelled: the hostile check's area walk,
    /// reputation and perception), for the viewer's one line when it changes.
    pub last: Option<Result<tsl_party::death::Outcome, ()>>,
    pub last_killed: Option<u32>,
    /// What the fallen's check and get-up did, as lines for the log (the viewer drains them).
    pub notes: Vec<String>,
    /// The hostile creature the last check found that sees a party member (Some(None): none), to tell a change only.
    pub keeping: Option<Option<u32>>,
    /// The party members told down (the next update's note is for the changes).
    pub down: Vec<u32>,
    /// Party members whose OnApplyDeath fired `death_auto_pause` since the client last drained them.
    pub death_auto_pauses: Vec<u32>,
    /// Controlled party leaders whose OnApplyDeath fired `player_death_gui` (switch to next living).
    pub player_death_switches: Vec<u32>,
}

impl TempDeath {
    /// The game overs called since the last take, as one: the client's to run.
    pub fn take_game_over(&mut self) -> bool {
        std::mem::take(&mut self.game_overs) > 0
    }
}

/// TempDeathUpdate on the simulation's party (tsl-party's `death`), after the frame's `elapsed_us` moved the timer on.
/// Nothing while no viewer plays the client (`TempDeath::enabled`). The hostile check of a party with someone down walks the
/// area's creatures for one whose reputation toward the last member is 10 or less and whose visible list holds a seen party
/// member (`sees_party_member`); five seconds without one and each fallen member is put at a safe location and given a
/// resurrection effect (`apply_resurrection`). What it did is told in `TempDeath::notes` (the viewer prints them): a member
/// down, the hostile that keeps the fallen down, the fallen getting up. A call the simulation cannot work out gives `Left`
/// (`last` records it) and the fallen do not get up that time.
pub fn temp_death_update(runner: &mut Runner, elapsed_us: u64) -> Option<Answer<tsl_party::death::Outcome>> {
    if !runner.server.temp_death.enabled {
        return None;
    }
    let t = &mut runner.server.temp_death;
    t.timer_us = t.timer_us.wrapping_add(elapsed_us);
    let out = run(runner, |w| tsl_party::death::temp_death_update(w));
    runner.server.temp_death.last = Some(out.map_err(|_| ()));
    if let Ok(o) = out {
        temp_death_notes(runner, o);
    }
    Some(out)
}

/// The lines for the log (TempDeath::notes): who is down, whether a hostile creature that sees the party keeps them down (told when
/// the answer changes, as the hostile check runs once a second), who got up.
fn temp_death_notes(runner: &mut Runner, out: tsl_party::death::Outcome) {
    let name = |runner: &Runner, id: u32| crate::action_log::who(runner, id);
    // Who is down now (a party member at 0 hit points or fewer) against who was told down.
    let now: Vec<u32> = runner.server.party.client_slots.iter().copied().filter(|&id| runner.current_hp(id).is_some_and(|hp| hp <= 0)).collect();
    let told = std::mem::take(&mut runner.server.temp_death.down);
    for &id in &now {
        if !told.contains(&id) {
            let line = format!("TempDeathUpdate: {} is down (0 hit points or fewer); the fallen get up after five seconds with no hostile creature near that sees a party member", name(runner, id));
            runner.server.temp_death.notes.push(line);
        }
    }
    for &id in &told {
        if !now.contains(&id) && out.got_up {
            let line = format!("TempDeathUpdate: {} got up: five seconds with no hostile creature that sees the party; put at a safe location within 5 m, a resurrection effect (type 4, instant, one hit point) and the raiseable flag", name(runner, id));
            runner.server.temp_death.notes.push(line);
        }
    }
    runner.server.temp_death.down = now;
    // The hostile check ran this frame when its clock is back at 0 (it counts a second, then is cleared).
    if out.any_down && !out.got_up && runner.server.temp_death.clocks[tsl_party::death::HOSTILE_CHECK] == 0 {
        let member = runner.server.party.client_slots.last().copied().unwrap_or(OBJECT_INVALID);
        let hostile = runner.server.area.as_ref().and_then(|a| {
            a.list.iter().map(|id| id.0).find(|&id| {
                let Some(c) = runner.creature_of(id) else { return false };
                let party = c.data.party_member != 0 || runner.server.party.creatures.contains(&id);
                !party && runner.reputation(id, member).is_some_and(|r| r <= tsl_party::death::HOSTILE_REPUTATION) && runner.server.state(id).is_some_and(|s| s.perception.visible.iter().any(|e| e.flags & 1 != 0 && (runner.server.party.creatures.contains(&e.id) || runner.creature_of(e.id).is_some_and(|p| p.data.party_member != 0))))
            })
        });
        if runner.server.temp_death.keeping != Some(hostile) {
            runner.server.temp_death.keeping = Some(hostile);
            let line = match hostile {
                Some(h) => format!("TempDeathUpdate: {} is hostile (reputation 10 or less) and sees a party member: the fallen stay down and the five seconds start again", name(runner, h)),
                None => "TempDeathUpdate: no hostile creature sees the party: the five seconds count".to_string(),
            };
            runner.server.temp_death.notes.push(line);
        }
    }
    if !out.any_down {
        runner.server.temp_death.keeping = None;
    }
}

// --- the script routines --------------------------------------------------------------------

fn int_arg(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn object_arg(args: &[Value], i: usize) -> Option<u32> {
    match args.get(i)? {
        Value::Object(v) => Some(*v),
        _ => None,
    }
}

fn string_arg(args: &[Value], i: usize) -> Option<Vec<u8>> {
    match args.get(i)? {
        Value::String(v) => Some(v.chars().map(|c| c as u32 as u8).collect()),
        _ => None,
    }
}

fn push_int(v: i32) -> HostAnswer {
    HostAnswer::Push(vec![Value::Int(v)])
}

fn void() -> HostAnswer {
    HostAnswer::Push(Vec::new())
}

fn left(a: Answer<HostAnswer>) -> HostAnswer {
    a.unwrap_or(HostAnswer::NotModelled("the party's standalone code reached a game function the simulation has no model of"))
}

/// SetInfluence: the value clamped to 0-100, the table's setter
/// and on a change the GUI's notice 9 (up) or 10 (down) with the NPC number and on
/// the NPC's creature (GetNPCObject(npc, 0, 1): never made here).
pub fn set_influence_script<W: World + ?Sized>(w: &mut W, npc: i32, value: i32) -> Answer<()> {
    let id = members::get_npc_object(w, npc, 0, 1)?;
    let creature = w.creature_exists(id);
    let old = ptable::influence(w, npc) as i32;
    let value = value.clamp(0, 100);
    ptable::set_influence(w, npc, value);
    if old != value {
        w.gui_notify(if old < value { 9 } else { 10 }, npc);
        if creature {
            w.update_alignment(id);
        }
    }
    Ok(())
}

/// ModifyInfluence (routine 797): an influence never read yet (-1) first becomes 50; the sum
/// (wrapping, clamped to 0-100 by the sign of the sum and 100) is set; on a change notice 9 for a
/// positive change, else 10, and the creature's update.
pub fn modify_influence_script<W: World + ?Sized>(w: &mut W, npc: i32, delta: i32) -> Answer<()> {
    let id = members::get_npc_object(w, npc, 0, 1)?;
    let creature = w.creature_exists(id);
    let mut old = ptable::influence(w, npc) as i32;
    if old == -1 {
        ptable::set_influence(w, npc, 0x32);
        old = 0x32;
    }
    let sum = old.wrapping_add(delta);
    let new = sum.clamp(0, 100);
    ptable::set_influence(w, npc, new);
    if old != new {
        w.gui_notify(if delta > 0 { 9 } else { 10 }, npc);
        if creature {
            w.update_alignment(id);
        }
    }
    Ok(())
}

/// One of `ROUTINES`, answered over the host's runner; None for another routine. The scripts the
/// standalone code asked to run (k_level_dlg) run when the call has finished, nested in the script.
pub fn answer(host: &mut Host<'_>, name: &str, a: &[Value], vm: &mut Vm<'_>) -> Option<HostAnswer> {
    if !ROUTINES.contains(&name) {
        return None;
    }
    let bad = HostAnswer::NotModelled("arguments of unexpected types");
    let no_table = || HostAnswer::NotModelled("no party table");
    let party_table = host.runner.server.party.table.is_some();
    let (answer, scripts) = {
        let runner = &mut *host.runner;
        match name {
            // : for a creature (and xp above 0) the GUI's notice 2 when it is a party
            // member, then the party's experience when there is a table.
            "GiveXPToCreature" => {
                let (Some(id), Some(xp)) = (object_arg(a, 0), int_arg(a, 1)) else { return Some(bad) };
                with_world(runner, |w| {
                    if xp < 1 || !w.creature_exists(id) {
                        return Ok(void());
                    }
                    if w.party_member(id) != 0 {
                        w.gui_notify(tsl_party::xp::NOTICE_XP, xp);
                    }
                    if party_table {
                        give_party_xp(w, xp, 1)?;
                    }
                    Ok(void())
                })
            }
            // : the plot.2da row by label.
            "GivePlotXP" => {
                let (Some(label), Some(percent)) = (string_arg(a, 0), int_arg(a, 1)) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| plot_xp(w, Row::Label(&label), percent).map(|()| void()))
            }
            // : SetExperience(xp, 1) on the creature's stats, for xp of 0 or more.
            "SetXP" => {
                let (Some(id), Some(xp)) = (object_arg(a, 0), int_arg(a, 1)) else { return Some(bad) };
                with_world(runner, |w| {
                    if xp >= 0 && w.creature_exists(id) {
                        set_experience(w, id, xp as u32, 1)?;
                    }
                    Ok(void())
                })
            }
            "SetPlanetSelectable" | "SetPlanetAvailable" => {
                let (Some(planet), Some(value)) = (int_arg(a, 0), int_arg(a, 1)) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| {
                    if name == "SetPlanetSelectable" {
                        ptable::set_planet_selectable(w, planet as u32, value as u32);
                    } else {
                        ptable::set_planet_available(w, planet as u32, value as u32);
                    }
                    Ok(void())
                })
            }
            "GetPlanetSelectable" | "GetPlanetAvailable" => {
                let Some(planet) = int_arg(a, 0) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| {
                    let v = if name == "GetPlanetSelectable" { ptable::planet_selectable(w, planet as u32) } else { ptable::planet_available(w, planet as u32) };
                    Ok(push_int(v as i32))
                })
            }
            "GetSelectedPlanet" => {
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| Ok(push_int(int(w, at::GALAXY_SELECTED))))
            }
            "AddAvailableNPCByTemplate" | "AddAvailablePUPByTemplate" => {
                let (Some(n), Some(template)) = (int_arg(a, 0), string_arg(a, 1)) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| {
                    let r = if name == "AddAvailableNPCByTemplate" { members::add_available_npc_by_template(w, n, &template)? } else { members::add_available_puppet_by_template(w, n, &template)? };
                    Ok(push_int(r as i32))
                })
            }
            "AddAvailableNPCByObject" | "AddAvailablePUPByObject" => {
                let (Some(n), Some(id)) = (int_arg(a, 0), object_arg(a, 1)) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| {
                    let r = if name == "AddAvailableNPCByObject" { members::add_available_npc(w, n, id)? } else { members::add_available_puppet(w, n, id)? };
                    Ok(push_int(r as i32))
                })
            }
            "RemoveAvailableNPC" => {
                let Some(n) = int_arg(a, 0) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| Ok(push_int(ptable::remove_available(w, n) as i32)))
            }
            "AssignPUP" => {
                let (Some(p), Some(n)) = (int_arg(a, 0), int_arg(a, 1)) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| Ok(push_int(members::assign_puppet(w, p, n)? as i32)))
            }
            "SpawnAvailablePUP" => {
                let Some(p) = int_arg(a, 0) else { return Some(bad) };
                let Some((position, orientation)) = runner.location(a, 1) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| Ok(HostAnswer::Push(vec![Value::Object(members::spawn_puppet(w, p, 1, position, orientation, 1)?)])))
            }
            "AddPartyPuppet" => {
                let (Some(p), Some(id)) = (int_arg(a, 0), object_arg(a, 1)) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| {
                    let joined = members::add_puppet(w, p, id)?;
                    if joined != 0 {
                        if w.client_creature_exists(id) {
                            w.client_puppet_in_party(id);
                        }
                        if w.creature_exists(id) {
                            w.set_puppet_in_party(id, 1);
                        }
                    }
                    Ok(push_int(joined as i32))
                })
            }
            // : the puppet number whose creature it is, its owner
            // the owner's id or OBJECT_INVALID.
            "GetPUPOwner" => {
                let Some(id) = object_arg(a, 0) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| {
                    let p = puppet_of(w, id);
                    let owner = members::puppet_owner(w, p)?;
                    Ok(HostAnswer::Push(vec![Value::Object(owner.unwrap_or(OBJECT_INVALID))]))
                })
            }
            "GetIsPuppet" => {
                let Some(id) = object_arg(a, 0) else { return Some(bad) };
                with_world(runner, |w| Ok(push_int(if w.creature_exists(id) { w.handler_field(id, PUPPET_FLAG) as i32 } else { 0 })))
            }
            // : CSWPartyTable::SetSoloMode(on, 1).
            "SetSoloMode" => {
                let Some(on) = int_arg(a, 0) else { return Some(bad) };
                if !party_table {
                    return Some(no_table());
                }
                with_world(runner, |w| {
                    ptable::set_solo_mode(w, on as u32, 1);
                    Ok(void())
                })
            }
            "SetInfluence" | "ModifyInfluence" => {
                let (Some(n), Some(v)) = (int_arg(a, 0), int_arg(a, 1)) else { return Some(bad) };
                if !party_table {
                    return Some(void());
                }
                let prev_kreia_raw = if n == NPC_KREIA {
                    runner
                        .server
                        .party
                        .table
                        .as_ref()
                        .and_then(|t| t.influence.get(NPC_KREIA as usize).copied())
                        .unwrap_or(-1) as i32
                } else {
                    50
                };
                let res = with_world(runner, |w| {
                    if name == "SetInfluence" { set_influence_script(w, n, v)? } else { modify_influence_script(w, n, v)? }
                    Ok(void())
                });
                if n == NPC_KREIA {
                    let delta = if name == "SetInfluence" {
                        let prev_norm = if prev_kreia_raw < 0 { 50 } else { prev_kreia_raw.clamp(0, 100) };
                        v.clamp(0, 100) - prev_norm
                    } else {
                        v
                    };
                    record_kreia_influence_delta(runner, prev_kreia_raw, delta);
                }
                res
            }
            _ => return None,
        }
    };
    for script in scripts {
        host.execute_script(&script, 0, 0, vm);
    }
    Some(left(answer))
}

// --- PositionParty's client party ---------------------------------------------------------------

impl tsl_party::position::Placement for PartyWorld<'_> {
    /// The client party as the sim keeps it: what the standalone flow wrote, the follow points after a reset
    /// the formation's offsets in the two follower slots.
    fn client_read(&self, at: usize) -> u32 {
        use tsl_party::position::client;
        if let Some((position, yaw)) = self.points {
            let array = client::FOLLOW;
            if at >= array && at < array + client::POINTS as usize * client::POINT_SIZE {
                let field = (at - array) % client::POINT_SIZE;
                if field < 12 {
                    return position[field / 4].to_bits();
                }
                if field == 12 {
                    return yaw.to_bits();
                }
            }
            if client::CURSORS.iter().any(|&c| array + c == at) {
                return 0;
            }
        }
        if let Some(&v) = self.client.get(&at) {
            return v;
        }
        let formation = self.runner.server.party.formation;
        for (slot, offset) in [(1, formation.offsets[0]), (2, formation.offsets[1])] {
            let base = client::slot(slot, client::OFFSET);
            if (base..base + 12).contains(&at) {
                return offset[(at - base) / 4].to_bits();
            }
        }
        0
    }

    fn client_write(&mut self, at: usize, value: u32) {
        self.client.insert(at, value);
    }

    fn reset_follow_points(&mut self, position: Vec3, yaw: f32) {
        self.points = Some((position, yaw));
    }

    fn slot_creature(&self, slot: i32) -> Answer<Option<u32>> {
        let id = usize::try_from(slot).ok().and_then(|i| self.runner.server.party.client_slots.get(i)).copied();
        Ok(id.filter(|&id| self.in_area(id)))
    }

    /// Clear the creature's walk/path request state on follow-data reset.
    fn clear_walk_state(&mut self, id: u32) -> Answer<()> {
        if let Some(s) = self.runner.server.states.get_mut(&id) {
            s.motion.path = None;
        }
        Ok(())
    }

    fn test_safe_location(&self, id: u32, position: Vec3) -> Answer<bool> {
        let s = &self.runner.server;
        let area = s.area.as_ref().ok_or(Left)?;
        let data = self.data(id).ok_or(Left)?;
        let walker = crate::place::walker(data, &s.rules);
        tsl_walkmesh::test_safe_location_point(&area.walkmesh, area, position, &walker).map_err(|_| Left)
    }

    fn safe_location_lined(&mut self, position: Vec3, radius: f32, id: u32, out: &mut Vec3) -> Answer<()> {
        self.safe(position, radius, id, true, out)
    }
}

/// CSWPartyTable::PositionParty over the simulation (the standalone function; `Server::place_party`
/// is MovePlayerToArea's part and this one's formation maths).
pub fn position_party(runner: &mut Runner) -> Answer<()> {
    run(runner, |w| tsl_party::position::position_party(w))
}

// --- the client party's follow movement (CSWParty::Update each frame) ------------------------------

use tsl_party::client_party::{self as cp, ClientPartyEnv, Handle, PartyImage, layout as client_layout};
use tsl_party::follow_data::{self as follow_data, Statics};

/// The client's party (CSWParty) as its follow movement keeps it in the sim: the game's 0x1290
/// bytes, the follow statics, the
/// followers' "within 5 m" flags (CSWSCreaturePartyFollowInfo, which the sim's creatures
/// don't carry), and what Update asked of the client that the sim doesn't carry out yet (the
/// k_hen_* scripts, the video effects), noted in order. Off until `on` is set; then
/// [`client_party_frame`] runs CSWParty::Update each frame (`Runner::frame`).
#[derive(Clone, Debug, Default)]
pub struct ClientFollow {
    pub on: bool,
    pub image: Option<PartyImage>,
    pub statics: Statics,
    pub near: BTreeMap<u32, u32>,
    pub notes: Vec<String>,
    /// The leader's position and yaw the trail last took (ProcessPoint).
    pub last: Option<(Vec3, f32)>,
    /// ranges.2da by row: (PrimaryRange, SecondaryRange), each None where the cell is empty.
    ranges: Option<Vec<(Option<f32>, Option<f32>)>>,
    /// The leader's client creature's, its animation speed in m/s (SetSWAnimationSpeed's first
    /// argument): CSWPlayerControlCamRelative::Control sets it each frame from the drive
    /// (0 when the leader is not driven, or under 1 m/s); reads it as the pace the
    /// followers keep. The viewer hands it over (`PlaySim::sync_player`); a caller with no drive leaves 0.
    pub leader_rate: f32,
    /// What each follower's walk last asked of its client creature: CSWCCreature::LookAt(target, 8.0)
    /// from (OBJECT_INVALID: it moved, so it looks at nothing; the leader: it stood still).
    pub looks: BTreeMap<u32, u32>,
    /// The members the party selection's placement spawned fresh (no client creature until the client takes the
    /// server's next update: [`selection_place`]).
    fresh: Vec<u32>,
    /// Party companion IDs currently driven by an external real-time combat controller (`RedeemedPlaytest`).
    pub external_combat: std::collections::HashSet<u32>,
    /// Per-follower stuck detector: `(last_anchor_pos, stuck_seconds)` while lagging behind leader.
    stuck: BTreeMap<u32, (Vec3, f32)>,
    /// Per-follower empty-queue idle timer (seconds) for fast post-combat/post-dialog follow resumption.
    idle: BTreeMap<u32, f32>,
    /// Whether the previous frame had an active dialog or cutscene camera takeover.
    was_cinematic: bool,
    /// Leader position on the previous frame (used as actual-speed fallback when `leader_rate` is 0).
    last_leader_pos: Option<Vec3>,
}

impl ClientFollow {
    /// What a module change keeps of the follow movement: the switch, the ranges table and the leader's pace.
    /// The party's image, its trail and the followers' flags are made again by the next module's first
    /// `client_party_frame` (the party's follow data reset at the leader: the client's half of
    /// PositionParty's ResetAllFollowData, `reset_image`).
    pub fn next_module(&self) -> ClientFollow {
        ClientFollow { on: self.on, ranges: self.ranges.clone(), leader_rate: self.leader_rate, ..ClientFollow::default() }
    }

    /// Resets a single party follower's trail-following slot in `image` (clearing stale mode/wait
    /// state so the follower immediately re-locks onto the leader's trail from its live position).
    pub fn reset_follower_slot(&mut self, id: u32, at: Vec3) {
        let Some(slot) = self.index_of(id) else { return };
        if slot == 0 {
            return;
        }
        if let Some(image) = self.image.as_mut() {
            let s = slot as i32;
            image.write(client_layout::slot(s, client_layout::STATE), tsl_party::position::FOLLOW_RESET);
            image.write(client_layout::slot(s, 0x44), 0); // STEPS
            image.write(client_layout::slot(s, 0x68), 0); // AT_STALE
            image.write(client_layout::slot(s, client_layout::DIRECTION), 0); // WAIT_NEAR
            for (k, c) in at.iter().enumerate() {
                image.write(client_layout::slot(s, 0x5c) + 4 * k, c.to_bits());
            }
        }
        self.stuck.remove(&id);
        self.idle.remove(&id);
    }

    /// CSWParty::GetIndex(id) over the party the follow movement keeps (a slot below the
    /// count): None for no party yet (the image is made by the first `client_party_frame` while
    /// `on`), for OBJECT_INVALID and for a creature that holds no slot.
    pub fn index_of(&self, id: u32) -> Option<usize> {
        let image = self.image.as_ref()?;
        if id == OBJECT_INVALID {
            return None;
        }
        let count = (image.read(client_layout::COUNT) as i32).clamp(0, client_layout::SLOTS);
        (0..count).find(|&slot| image.read(client_layout::slot(slot, client_layout::ID)) == id).map(|slot| slot as usize)
    }
}

/// tsl-party's `ClientPartyEnv` over the simulation: ids are the sim's (the client's and the
/// server's are the same objects), a creature is its id, positions and facings are the area's,
/// the walker is `place::walker`'s, TestDirectLine is tsl-walkmesh's on the area (a creature in the
/// way answers -3 with no hit object), HasAction the sim's action queue; no GUI panel is ever up,
/// no video effect is on.
pub(crate) struct SimClientParty<'a> {
    runner: &'a mut Runner,
    follow: &'a mut ClientFollow,
}

impl SimClientParty<'_> {
    fn walker(&self, id: u32) -> Answer<tsl_walkmesh::Walker> {
        let c = self.runner.creature_of(id).ok_or(Left)?;
        Ok(crate::place::walker(&c.data, &self.runner.server.rules))
    }
    fn object(&self, id: u32) -> Answer<(Vec3, Vec3)> {
        let t = self.runner.thing(id).ok_or(Left)?;
        Ok((t.object().position(), t.object().orientation()))
    }
}

impl ClientPartyEnv for SimClientParty<'_> {
    fn party_read(&self, at: usize) -> u32 {
        self.follow.image.as_ref().map_or(0, |i| i.read(at))
    }
    fn party_write(&mut self, at: usize, value: u32) {
        if let Some(i) = self.follow.image.as_mut() {
            i.write(at, value);
        }
    }
    fn party_byte(&self, at: usize) -> u8 {
        self.follow.image.as_ref().map_or(0, |i| i.byte(at))
    }
    fn set_party_byte(&mut self, at: usize, value: u8) {
        if let Some(i) = self.follow.image.as_mut() {
            i.set_byte(at, value);
        }
    }
    fn statics(&mut self) -> &mut Statics {
        &mut self.follow.statics
    }
    fn client_to_server(&mut self, id: u32) -> Answer<u32> {
        Ok(id)
    }
    fn server_to_client(&mut self, id: u32) -> Answer<u32> {
        Ok(id)
    }
    fn server_creature(&mut self, id: u32) -> Answer<Option<Handle>> {
        Ok(self.runner.creature_of(id).map(|_| id))
    }
    fn client_creature(&mut self, id: u32) -> Answer<Option<Handle>> {
        Ok(self.runner.creature_of(id).map(|_| id))
    }
    fn server_creature_of(&mut self, client: Handle) -> Answer<Option<Handle>> {
        Ok(self.runner.creature_of(client).map(|_| client))
    }
    fn walk_radius(&self, c: Handle) -> Answer<f32> {
        Ok(self.walker(c)?.radius)
    }
    fn walk_height(&self, c: Handle) -> Answer<f32> {
        Ok(self.walker(c)?.height)
    }
    fn creature_position(&self, c: Handle) -> Answer<Vec3> {
        Ok(self.object(c)?.0)
    }
    fn has_action(&mut self, c: Handle, kind: u32) -> Answer<bool> {
        Ok(self.runner.server.state(c).is_some_and(|s| s.actions.has(kind)))
    }
    fn action_types(&self, c: Handle) -> Answer<Vec<u16>> {
        Ok(self.runner.server.state(c).map_or(Vec::new(), |s| s.actions.nodes.iter().map(|n| n.kind as u16).collect()))
    }
    fn follow_flag(&self, c: Handle) -> Answer<Option<u32>> {
        let member = self.runner.server.party.client_slots.iter().skip(1).any(|&id| id == c);
        Ok(member.then(|| self.follow.near.get(&c).copied().unwrap_or(0)))
    }
    fn set_follow_flag(&mut self, c: Handle, value: u32) -> Answer<()> {
        self.follow.near.insert(c, value);
        Ok(())
    }
    fn client_id(&self, c: Handle) -> Answer<u32> {
        Ok(c)
    }
    fn client_position(&self, c: Handle) -> Answer<Vec3> {
        Ok(self.object(c)?.0)
    }
    fn client_orientation(&self, c: Handle) -> Answer<Vec3> {
        Ok(self.object(c)?.1)
    }
    fn test_direct_line(&mut self, id: u32, from: Vec3, to: Vec3, radius: f32, height: f32, hit: Option<&mut u32>) -> Answer<i32> {
        let mut walker = self.walker(id)?;
        walker.radius = radius;
        walker.height = height;
        let area = self.runner.server.area.as_ref().ok_or(Left)?;
        let mut objects = tsl_walkmesh::HitWalkerObjects { objects: area, walker: &walker, hit: None };
        let line = tsl_walkmesh::test_direct_line(&area.walkmesh, from, to, radius, height, &mut objects).map_err(|_| Left)?;
        if let (Some(out), Some(blocker)) = (hit, objects.hit) {
            *out = blocker;
        }
        // The engine's codes: 1 clear, 0 off the walkmesh, -1 a wall, -2 a door or placeable, -3 a creature.
        Ok(line.engine_code())
    }
    /// CSWSArea::ComputeSafeLocation(&spot, radius, the creature's pathfinding information, 1, &out) on the creature's
    /// area (CSWParty::Reset's, for the followers' follow points): whether it found a place, `out` as the call leaves it.
    fn area_safe_location(&mut self, c: Handle, spot: Vec3, radius: f32, out: &mut Vec3) -> Answer<bool> {
        let walker = self.walker(c)?;
        let area = self.runner.server.area.as_ref().ok_or(Left)?;
        match area.compute_safe_location(spot, radius, &walker, true) {
            Ok(Some(found)) => {
                *out = found;
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(_) => Err(Left),
        }
    }
    fn gui_busy(&mut self) -> Answer<bool> {
        Ok(false)
    }
    fn video_effect(&mut self) -> Answer<u32> {
        Ok(0)
    }
    fn enable_video_effect(&mut self, effect: u32) -> Answer<()> {
        self.follow.notes.push(format!("EnableVideoEffect {effect}"));
        Ok(())
    }
    fn disable_video_effect(&mut self) -> Answer<()> {
        self.follow.notes.push("DisableVideoEffect".into());
        Ok(())
    }
    fn video_flag(&mut self) -> Answer<bool> {
        Ok(false)
    }
    fn ranges_float(&mut self, row: i32, column: &str, value: &mut f32) -> Answer<()> {
        if self.follow.ranges.is_none() {
            let table = self.runner.server.resman.read("ranges", tsl_formats::ResType(2017)).ok().flatten().and_then(|b| tsl_world::c2da::C2da::load(&b).ok());
            let rows = (0..0x20)
                .map(|row| {
                    let cell = |c: &[u8]| table.as_ref().map(|t| t.float_entry(row, c)).filter(|f| f.1).map(|f| f.0);
                    (cell(b"PrimaryRange"), cell(b"SecondaryRange"))
                })
                .collect();
            self.follow.ranges = Some(rows);
        }
        let cell = self.follow.ranges.as_ref().and_then(|r| r.get(row as usize)).and_then(|&(p, s)| if column == "PrimaryRange" { p } else { s });
        if let Some(v) = cell {
            *value = v;
        }
        Ok(())
    }
    fn run_script(&mut self, script: &str, id: u32) -> Answer<()> {
        self.follow.notes.push(format!("{script} {id:#x}"));
        Ok(())
    }
    fn follow_state(&mut self) -> Answer<i32> {
        Ok(self.runner.server.party.table.as_ref().map_or(0, |t| t.follow_state as i32))
    }

    // --- CSWParty::SetLeader's calls (`client_set_leader`, the client's change of character) ------

    /// Stats (IsPC).
    fn is_pc(&self, c: Handle) -> Answer<u32> {
        Ok(self.runner.creature_of(c).ok_or(Left)?.data.stats.is_pc)
    }
    /// kept with the creature's combat fields (0: never written, OBJECT_INVALID).
    fn last_target(&self, c: Handle) -> Answer<u32> {
        Ok(match crate::combat::field(&*self.runner, c, tsl_combat::CreatureField(0x548, 4)) {
            0 => OBJECT_INVALID,
            t => t,
        })
    }
    /// The client's last target (the viewer's selection): noted.
    fn set_last_target(&mut self, id: u32) -> Answer<()> {
        self.follow.notes.push(format!("SetLastTarget {id:#x}"));
        Ok(())
    }
    /// The client's room for the creature (the scene's): nothing in the sim.
    fn update_room(&mut self, _c: Handle) -> Answer<()> {
        Ok(())
    }
    /// The setter at with the leader's server id: the table's is its NPC number
    /// (-1 for the player's own character).
    fn table_set_leader(&mut self, id: u32) -> Answer<()> {
        let p = &mut self.runner.server.party;
        let npc = p.creatures.iter().position(|&c| c == id).and_then(|i| p.npcs.get(i).copied()).unwrap_or(-1);
        p.set_leader_npc(npc);
        Ok(())
    }
    /// CSWSPlayer::SetGameObject: the player controls the creature (GetFirstPC,
    /// `Party::controlled_creature`).
    fn set_player_game_object(&mut self, c: Handle) -> Answer<()> {
        self.runner.server.party.controlled = Some(c);
        Ok(())
    }
    fn set_perception_ranges(&mut self, c: Handle, primary: f32, secondary: f32) -> Answer<()> {
        self.runner.set_perception_ranges(c, (primary, secondary), "SetLeader");
        Ok(())
    }
    /// The new leader's visible list emptied, its entries deleted.
    fn clear_perception(&mut self, c: Handle) -> Answer<()> {
        self.runner.clear_perception(c);
        Ok(())
    }
    /// CSWSCreature::SetVisibilityList: the list emptied, then `from`'s entries.
    fn set_visibility_list(&mut self, c: Handle, from: Option<Handle>) -> Answer<()> {
        self.runner.set_visibility_list(c, from);
        Ok(())
    }
    /// CSWSCreature::UpdateVisibleList(0): the sim's perception (perception.rs).
    fn update_visible_list(&mut self, c: Handle) -> Answer<()> {
        crate::perception::update(self.runner, c, 0);
        let n = self.runner.server.state(c).map_or(0, |s| s.perception.visible.len());
        self.runner.party_note(format!("party: SetLeader: the visible list of {c:#x} built again ({n} entries)"));
        Ok(())
    }
    /// bit 0, the client creature's combat mode: the sim's combat state.
    fn client_flags(&self, c: Handle) -> Answer<u32> {
        Ok(crate::combat::in_combat(&*self.runner, c) as u32)
    }
    /// The client's combat mode and the GUI's combat message: noted.
    fn set_combat_mode(&mut self, flag: u32) -> Answer<()> {
        self.follow.notes.push(format!("SetCombatMode {flag}"));
        Ok(())
    }
    fn gui_combat_message(&mut self, message: u32) -> Answer<()> {
        self.follow.notes.push(format!("SetCombatMessage {message:#x}"));
        Ok(())
    }
}

/// One frame of the client party's follow movement over the sim, while `ClientFollow::on`: the
/// party made once by the standalone constructor with its trail reset at
/// the leader (`reset_image`, the client's half of PositionParty's ResetAllFollowData); its slots and
/// formation taken from the sim's party (`client_slots`, `formation`); the leader's position
/// taken onto the trail when it moved (ProcessPoint with the yaw of its facing, as the leader's
/// walk does each step: here once a frame); then CSWParty::Update(dt). A formation the
/// TestAndResetPath in it mirrored goes back to the sim's party.
pub fn client_party_frame(runner: &mut Runner, dt: f32) -> Answer<()> {
    if !runner.server.party.client_follow.on {
        return Ok(());
    }
    let mut follow = std::mem::take(&mut runner.server.party.client_follow);
    let result = follow_frame(runner, &mut follow, dt);
    runner.server.party.client_follow = follow;
    result
}

/// The client's half of CSWParty::ResetAllFollowData(&position, yaw, flag) on the party image: CSWParty::Reset
/// (the trail and, with `flag`, the followers' follow points 1.5 m and 3 m behind), then each of the three slots' follow
/// mode set to -1, its heading and
/// follow point set to the position, their path indices to 0. (the game's loop over the slot characters, their walk
/// state and an unsafe place, is the server's half: `reset_all_follow_data` below.)
pub(crate) fn reset_image<E: ClientPartyEnv + ?Sized>(env: &mut E, position: Vec3, yaw: f32, flag: bool) -> Answer<()> {
    cp::reset(env, position, yaw, flag)?;
    for slot in 0..client_layout::SLOTS {
        env.party_write(client_layout::slot(slot, client_layout::STATE), tsl_party::position::FOLLOW_RESET);
        for (k, c) in position.iter().enumerate() {
            env.party_write(client_layout::slot(slot, client_layout::HEAD_POINT) + 4 * k, c.to_bits());
            env.party_write(client_layout::slot(slot, client_layout::FOLLOW_POINT) + 4 * k, c.to_bits());
        }
        env.party_write(client_layout::slot(slot, client_layout::HEAD_PATH), 0);
        env.party_write(client_layout::slot(slot, client_layout::FOLLOW_PATH), 0);
    }
    Ok(())
}

/// What a reset of the follow data did, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowReset {
    /// The follow movement is off in this run (`ClientFollow::on`): no party keeps a trail, nothing follows.
    Off,
    /// It is on but the party's first frame has not run: the image is made then, its trail reset at the leader.
    NoImageYet,
    /// The image reset and the slot characters looked at.
    Done,
}

pub fn reset_follow_movement(runner: &mut Runner, position: Vec3, yaw: f32, flag: bool) -> Answer<FollowReset> {
    if !runner.server.party.client_follow.on {
        return Ok(FollowReset::Off);
    }
    if runner.server.party.client_follow.image.is_none() {
        return Ok(FollowReset::NoImageYet);
    }
    let mut follow = std::mem::take(&mut runner.server.party.client_follow);
    let image = {
        let mut env = SimClientParty { runner: &mut *runner, follow: &mut follow };
        reset_image(&mut env, position, yaw, flag)
    };
    if image.is_ok() {
        follow.last = Some((position, yaw));
    }
    runner.server.party.client_follow = follow;
    image?;
    reset_all_follow_data(runner, position, yaw)?;
    Ok(FollowReset::Done)
}

/// The client party's standalone functions over the simulation, for the follow walk (walk/follow.rs:
/// RecaulateFollowPoint, GetPointBackFromStart, ProcessPoint): the follow image taken out
/// of the party for the call (the env borrows the runner beside it). None while the party's image is
/// not made (`ClientFollow::on` and a first `client_party_frame`).
pub(crate) fn with_client_party<R>(runner: &mut Runner, f: impl FnOnce(&mut SimClientParty<'_>) -> R) -> Option<R> {
    runner.server.party.client_follow.image.as_ref()?;
    let mut follow = std::mem::take(&mut runner.server.party.client_follow);
    let result = {
        let mut env = SimClientParty { runner: &mut *runner, follow: &mut follow };
        f(&mut env)
    };
    runner.server.party.client_follow = follow;
    Some(result)
}

fn follow_frame(runner: &mut Runner, follow: &mut ClientFollow, dt: f32) -> Answer<()> {
    let slots: Vec<u32> = runner.server.party.client_slots.clone();
    let formation = runner.server.party.formation;
    let leader = slots.first().copied().filter(|&id| runner.creature_of(id).is_some());
    let fresh = follow.image.is_none();
    if fresh {
        follow.image = Some(PartyImage::default());
    }
    // No leader's step taken yet: the follow data is reset at the leader (the first frame, or the first frame
    // that has a leader), the client's half of what PositionParty's ResetAllFollowData does after a module's party is
    // placed (the slot characters' half is the placement's own: `position_party`).
    let untouched = follow.last.is_none();
    let mut env = SimClientParty { runner, follow };
    if fresh {
        cp::construct(&mut env);
    }
    for slot in 0..client_layout::SLOTS {
        let id = slots.get(slot as usize).copied().unwrap_or(OBJECT_INVALID);
        env.party_write(client_layout::slot(slot, client_layout::ID), id);
    }
    env.party_write(client_layout::COUNT, slots.len().min(client_layout::SLOTS as usize) as u32);
    for (slot, offset) in [(1, formation.offsets[0]), (2, formation.offsets[1])] {
        for (k, c) in offset.iter().enumerate() {
            env.party_write(client_layout::slot(slot, client_layout::OFFSET) + 4 * k, c.to_bits());
        }
    }
    env.set_party_byte(client_layout::INVERTED, formation.inverted as u8);
    if let Some(id) = leader {
        let (position, facing) = env.object(id)?;
        let yaw = follow_data::yaw(facing);
        if fresh || untouched {
            reset_image(&mut env, position, yaw, false)?;
        }
        if env.follow.last.is_none_or(|(p, _)| p != position) {
            follow_data::process_point(&mut env, position, yaw)?;
            env.follow.last = Some((position, yaw));
        }
    }
    let notes_before = env.follow.notes.len();
    cp::update(&mut env, dt)?;
    let read = |env: &SimClientParty, slot: i32| -> Vec3 { [0, 1, 2].map(|k| f32::from_bits(env.party_read(client_layout::slot(slot, client_layout::OFFSET) + 4 * k))) };
    let offsets = [read(&env, 1), read(&env, 2)];
    let inverted = env.party_byte(client_layout::INVERTED) != 0;
    let f = &mut env.runner.server.party.formation;
    f.offsets = offsets;
    f.inverted = inverted;
    // Collect any newly noted `k_hen_*` scripts (`k_hen_retreat`, `k_hen_enter5m`, `k_hen_exit5m`)
    // emitted by `cp::update` while keeping `follow.notes` populated (bounded to 512 entries so it
    // never leaks over multi-hour sessions, while preserving entries for tests).
    let pending_scripts: Vec<(String, u32)> = env
        .follow
        .notes
        .get(notes_before..)
        .unwrap_or(&[])
        .iter()
        .filter_map(|note| {
            let (name, id) = note.split_once(' ')?;
            if matches!(name, cp::RETREAT | cp::ENTER_5M | cp::EXIT_5M) {
                let oid = u32::from_str_radix(id.trim_start_matches("0x"), 16).ok()?;
                Some((name.to_string(), oid))
            } else {
                None
            }
        })
        .collect();
    if env.follow.notes.len() > 512 {
        let drop = env.follow.notes.len() - 512;
        env.follow.notes.drain(..drop);
    }
    drop(env);
    let in_dialog = runner.server.dialogue.gui_state != 0
        || (runner.server.dialogue.gui_owner != 0 && runner.server.dialogue.gui_owner != OBJECT_INVALID);
    let in_cutscene = runner.server.cutscene.camera_mode != 0;
    let solo = runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
    if !runner.hold_scripts && !in_dialog && !in_cutscene && !solo {
        for (name, id) in pending_scripts {
            if !follow.external_combat.contains(&id)
                && runner.creature_of(id).is_some()
                && !runner.dead_or_dying(id)
                && runner.commandable(id)
            {
                let mut lenient = crate::script::Lenient::new(&runner.scripts.defs);
                runner.run_script(name.as_bytes(), id, &mut lenient);
            }
        }
    }
    maintain_party_follow(runner, follow, dt, &slots, leader);
    Ok(())
}

/// Pauses active party-follow locomotion (`FOLLOW_LEADER`, movement state 3) when a dialogue or
/// cutscene begins so companions immediately hold still cleanly in frame instead of skating along
/// pre-dialogue follow trails (explicit scripted cutscene `ActionMoveTo*` moves in movement state 0
/// remain completely untouched).
pub fn pause_party_follow_for_dialog(runner: &mut Runner) {
    let now = runner.now();
    let party: Vec<u32> = runner.server.party.creatures.clone();
    let leader = runner.server.party.controlled_creature();
    for id in party {
        if id == leader || id == 0 || id == OBJECT_INVALID {
            continue;
        }
        let is_following = runner
            .server
            .state(id)
            .is_some_and(|s| s.motion.movement_state == tsl_walkmesh::walk::state::FOLLOW as i32);
        if is_following {
            let st = runner.server.state_mut(id);
            st.motion.walk_started = now;
            if matches!(st.motion.animation, 0x2712 | 0x2713 | 0x2714 | 0x276d | 0x276e) {
                st.motion.animation = 0x2710;
            }
        }
    }
    runner.server.party.client_follow.was_cinematic = true;
}

/// Companion follow reliability layer running each frame while `ClientFollow::on`:
/// 1. Strictly hands-off during dialogs, cutscenes (`camera_mode != 0`), Solo Mode, combat,
///    or deterministic script replays (`hold_scripts`) — never interferes with cutscene staging!
/// 2. Cleanly resumes `ActionFollowLeader` (`0x3d`) when a follower becomes idle after combat,
///    dialog/cutscene end, door use, or being bumped out of a doorway.
/// 3. Smoothly assists followers wedged at narrow doorway corners or disconnected `.pth` islands
///    (always honoring walls, closed doors, and placeables).
/// 4. Applies vanilla-style graceful out-of-sight rubber-band catch-up ONLY when a follower is
///    genuinely stuck far behind the leader (`>= 12 m` for `>= 4 s` or `>= 22 m` for `>= 2 s`),
///    landing on verified walkable ground behind the leader on the leader's side of closed doors.
fn maintain_party_follow(runner: &mut Runner, follow: &mut ClientFollow, dt: f32, slots: &[u32], leader: Option<u32>) {
    if runner.hold_scripts || dt <= 0.0 || !dt.is_finite() {
        return;
    }
    let dt = dt.min(0.25);
    let in_dialog = runner.server.dialogue.gui_state != 0
        || (runner.server.dialogue.gui_owner != 0 && runner.server.dialogue.gui_owner != OBJECT_INVALID);
    let in_cutscene = runner.server.cutscene.camera_mode != 0;
    let solo = runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
    let cinematic = in_dialog || in_cutscene;
    if cinematic || solo {
        if cinematic {
            follow.was_cinematic = true;
        }
        follow.stuck.clear();
        follow.idle.clear();
        if let Some(lid) = leader
            && let Some(t) = runner.thing(lid)
        {
            follow.last_leader_pos = Some(t.object().position());
        }
        return;
    }
    let Some(leader_id) = leader else { return };
    let Some((leader_pos, leader_ori)) = runner.thing(leader_id).map(|t| (t.object().position(), t.object().orientation())) else {
        return;
    };
    // Actual horizontal leader speed fallback when drive speed is 0 (click-to-move / Redeemed moves).
    if let Some(prev) = follow.last_leader_pos {
        let dx = leader_pos[0] - prev[0];
        let dy = leader_pos[1] - prev[1];
        let dist = (dx * dx + dy * dy).sqrt();
        if dist > 1e-4 && dist < 4.0 && follow.leader_rate <= 0.1 {
            follow.leader_rate = (dist / dt).min(8.0);
        }
    }
    follow.last_leader_pos = Some(leader_pos);

    let just_exited_cinematic = std::mem::replace(&mut follow.was_cinematic, false);
    if just_exited_cinematic {
        // Clear any stale 7m `WAIT_NEAR` lock and stale trail target left behind by cutscene staging
        // (e.g. Harbinger Sion/Kreia scene) so companions resume smoothly once control returns!
        if let Some(img) = follow.image.as_mut() {
            for s in 1..client_layout::SLOTS {
                img.write(client_layout::slot(s, client_layout::DIRECTION), 0);
                img.write(client_layout::slot(s, 0x68), 1); // AT_STALE
            }
        }
    }

    let followers: Vec<(usize, u32)> = slots
        .iter()
        .enumerate()
        .skip(1)
        .filter(|&(_, &id)| id != OBJECT_INVALID && id != leader_id)
        .map(|(s, &id)| (s, id))
        .collect();
    if followers.is_empty() {
        return;
    }

    for (slot_idx, id) in followers {
        if follow.external_combat.contains(&id)
            || runner.creature_of(id).is_none()
            || runner.dead_or_dying(id)
            || !runner.commandable(id)
            || crate::combat::in_combat(runner, id)
            || crate::creature_stats::debilitated(runner, id, false).unwrap_or(false)
        {
            follow.stuck.remove(&id);
            follow.idle.remove(&id);
            continue;
        }
        // Leave explicitly scripted non-follow actions (e.g. player-ordered unlock/open/use/attack)
        // untouched; only manage empty queues or active follow/recovery queues.
        let (queue_empty, has_follow, head_is_nopath_wait) = runner
            .server
            .state(id)
            .map(|s| {
                let nodes = &s.actions.nodes;
                let empty = nodes.is_empty();
                let has_f = s.actions.has(tsl_nwscript::commands::actions::kind::FOLLOW_LEADER);
                let nopath_wait = nodes.front().is_some_and(|n| n.kind == tsl_nwscript::commands::actions::kind::WAIT)
                    && nodes.iter().skip(1).any(|n| {
                        n.kind == tsl_nwscript::commands::actions::kind::FOLLOW_LEADER || n.kind == 0x40
                    });
                (empty, has_f, nopath_wait)
            })
            .unwrap_or((true, false, false));

        // 1. Fast post-combat / post-dialog / post-bump ActionFollowLeader resumption (0.20s grace).
        if queue_empty {
            let idle = follow.idle.entry(id).or_insert(0.0);
            *idle += dt;
            if *idle >= 0.20 || just_exited_cinematic {
                *idle = 0.0;
                runner.queue_mut(id).add(
                    tsl_nwscript::commands::actions::kind::FOLLOW_LEADER,
                    tsl_nwscript::commands::actions::GROUP_NEW,
                    Vec::new(),
                );
                if let Some(img) = follow.image.as_mut() {
                    let s = slot_idx as i32;
                    img.write(client_layout::slot(s, client_layout::DIRECTION), 0); // clear WAIT_NEAR
                    img.write(client_layout::slot(s, 0x68), 1); // AT_STALE
                }
            }
            continue;
        } else {
            follow.idle.remove(&id);
        }

        if !has_follow {
            follow.stuck.remove(&id);
            continue;
        }

        // 2. Cap stuck 2-4 s `NoPath` follower sleeps (e.g. broken .pth islands like 103per or
        //    just-opened doors) so followers recover promptly instead of freezing.
        if head_is_nopath_wait
            && let Some(front) = runner.server.state_mut(id).actions.nodes.front_mut()
            && let Some(crate::actions::Param::Float(sec)) = front.params.first_mut()
            && *sec > 0.30
        {
            *sec = 0.30;
        }

        let Some(pos) = runner.thing(id).map(|t| t.object().position()) else { continue };
        let dx = leader_pos[0] - pos[0];
        let dy = leader_pos[1] - pos[1];
        let dist = (dx * dx + dy * dy).sqrt();

        // 3. Clear vanilla's 7 m `WAIT_NEAR` stall once the leader moves more than 2.5 m away.
        if dist > 2.5
            && let Some(img) = follow.image.as_mut()
        {
            let s = slot_idx as i32;
            if img.read(client_layout::slot(s, client_layout::DIRECTION)) != 0 {
                img.write(client_layout::slot(s, client_layout::DIRECTION), 0);
            }
        }

        if dist <= 3.8 {
            follow.stuck.remove(&id);
            continue;
        }

        let entry = follow.stuck.entry(id).or_insert((pos, 0.0));
        let moved = ((pos[0] - entry.0[0]).powi(2) + (pos[1] - entry.0[1]).powi(2)).sqrt();
        if moved >= 0.35 {
            *entry = (pos, 0.0);
            continue;
        }
        entry.1 += dt;
        let stuck_s = entry.1;

        // 4. Tier 1 — Smooth Doorway/Trail Unstick (`stuck >= 0.9s && dist > 3.8m`):
        //    Walk directly along the newest reachable trail point (or toward the leader) using
        //    `test_direct_line` (walls + closed doors + placeables always respected; fellow party
        //    members ignored so narrow doorways never jam).
        if stuck_s >= 0.9 {
            let mut candidate_targets: Vec<Vec3> = Vec::with_capacity(8);
            if let Some(img) = follow.image.as_ref() {
                let filled = (img.read(client_layout::FOLLOW + follow_data::at::FILLED) as i32).clamp(0, follow_data::at::POINTS);
                let head = img.read(client_layout::FOLLOW + follow_data::at::HEAD) as i32;
                let mut cursor = follow_data::before(head);
                let sample = filled.min(18);
                for _ in 0..sample {
                    if let Ok(base) = follow_data::path_data(cursor) {
                        let p = [0, 1, 2].map(|k| f32::from_bits(img.read(base + 4 * k)));
                        let d2 = (p[0] - pos[0]).powi(2) + (p[1] - pos[1]).powi(2);
                        if d2 > 0.25 {
                            candidate_targets.push(p);
                        }
                    }
                    cursor = follow_data::before(cursor);
                }
            }
            candidate_targets.push(leader_pos);

            let mut stepped = false;
            if let Some(mut walker) = runner.creature_of(id).map(|c| c.pathfind)
                && let Some(area) = runner.server.area.as_ref()
            {
                let others: Vec<u32> = slots.iter().copied().filter(|&cid| cid != id && cid != OBJECT_INVALID).take(2).collect();
                if let Some(&a) = others.first() {
                    walker.ignore[0] = a;
                }
                if let Some(&b) = others.get(1) {
                    walker.ignore[1] = b;
                }
                let narrow_r = (walker.radius - 0.1).max(0.22);
                walker.radius = narrow_r;
                let run_mps = (runner.speed(id, true) / 1000.0).clamp(3.2, 7.5);
                let step_len = (run_mps * dt).clamp(0.05, 0.45);
                for target in candidate_targets {
                    let tx = target[0] - pos[0];
                    let ty = target[1] - pos[1];
                    let tlen = (tx * tx + ty * ty).sqrt();
                    if tlen < 0.25 {
                        continue;
                    }
                    let dir = [tx / tlen, ty / tlen, 0.0];
                    let adv = step_len.min(tlen);
                    let mut next = [pos[0] + dir[0] * adv, pos[1] + dir[1] * adv, pos[2]];
                    if let Ok((h, found)) = tsl_walkmesh::compute_height(&area.walkmesh, next, true, None)
                        && found.room.is_some()
                    {
                        next[2] = h;
                    } else {
                        continue;
                    }
                    let mut objects = tsl_walkmesh::WalkerObjects { objects: area, walker: &walker };
                    let clear = tsl_walkmesh::test_direct_line(&area.walkmesh, pos, next, narrow_r, walker.height, &mut objects)
                        == Ok(tsl_walkmesh::DirectLine::Clear);
                    if clear {
                        runner.set_position(id, next);
                        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                            c.data.object.set_orientation(dir.map(f32::to_bits));
                        }
                        runner.update_subareas_on_move(id, pos, next, crate::subarea::Crossing::Walked, false);
                        if let Some(img) = follow.image.as_mut() {
                            let s = slot_idx as i32;
                            for (k, c) in next.iter().enumerate() {
                                img.write(client_layout::slot(s, 0x5c) + 4 * k, c.to_bits());
                            }
                            img.write(client_layout::slot(s, 0x68), 0); // AT_STALE = 0
                            img.write(client_layout::slot(s, 0x44), 0); // STEPS = 0
                        }
                        stepped = true;
                        break;
                    }
                }
            }
            if stepped {
                continue;
            }
        }

        // 5. Tier 2 — Graceful Out-of-Sight Rubber-Band Catch-Up (matching vanilla KOTOR II):
        //    Triggers ONLY when genuinely stuck far behind (`>= 12 m` for `>= 4.0 s` or `>= 22 m`
        //    for `>= 2.0 s`), never while stealthed, and places the follower at a safe walkable
        //    spot behind the leader on the leader's side of any closed doors.
        let stealthed = runner.server.state(id).is_some_and(|s| s.perception.stealth_mode != 0);
        let far_stuck = !stealthed && ((stuck_s >= 4.0 && dist >= 12.0) || (stuck_s >= 2.0 && dist >= 22.0));
        if far_stuck
            && let Some(walker) = runner.creature_of(id).map(|c| c.pathfind)
            && let Some(area) = runner.server.area.as_ref()
        {
            let los_clear = area.walkmesh.clear_line_of_sight(
                [leader_pos[0], leader_pos[1], leader_pos[2] + 1.4],
                [pos[0], pos[1], pos[2] + 1.4],
            ).map(|r| r.is_ok()).unwrap_or(false);
            if !los_clear || dist >= 18.0 {
                let flen = (leader_ori[0] * leader_ori[0] + leader_ori[1] * leader_ori[1]).sqrt();
                let fwd = if flen > 1e-4 { [leader_ori[0] / flen, leader_ori[1] / flen, 0.0] } else { [0.0, 1.0, 0.0] };
                let right = [fwd[1], -fwd[0], 0.0];
                let side = if slot_idx % 2 == 1 { -0.9f32 } else { 0.9f32 };
                let back = 1.6 + 0.7 * slot_idx as f32;
                let desired = [
                    leader_pos[0] - fwd[0] * back + right[0] * side,
                    leader_pos[1] - fwd[1] * back + right[1] * side,
                    leader_pos[2],
                ];
                let mut chosen: Option<Vec3> = None;
                for seed in [desired, leader_pos] {
                    if let Ok(Some(cand)) = area.compute_safe_location(seed, 4.0, &walker, true) {
                        let same_side = tsl_walkmesh::door_in_the_way(
                            area,
                            leader_pos,
                            cand,
                            leader_pos[2].min(cand[2]) - 0.1,
                            leader_pos[2].max(cand[2]) + walker.height,
                            walker.radius,
                            &[],
                        )
                        .unwrap_or(None)
                        .is_none();
                        if same_side && area.walkmesh.position_walkable(cand).unwrap_or(false) {
                            chosen = Some(cand);
                            break;
                        }
                    }
                }
                if let Some(spot) = chosen {
                    runner.set_position(id, spot);
                    let to_l = [leader_pos[0] - spot[0], leader_pos[1] - spot[1], 0.0];
                    let tl = (to_l[0] * to_l[0] + to_l[1] * to_l[1]).sqrt();
                    let face = if tl > 1e-4 { [to_l[0] / tl, to_l[1] / tl, 0.0] } else { fwd };
                    if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                        c.data.object.set_orientation(face.map(f32::to_bits));
                    }
                    runner.update_subareas_on_jump(id, spot, true);
                    runner.clear_all_actions(id, false);
                    runner.queue_mut(id).add(
                        tsl_nwscript::commands::actions::kind::FOLLOW_LEADER,
                        tsl_nwscript::commands::actions::GROUP_NEW,
                        Vec::new(),
                    );
                    follow.reset_follower_slot(id, spot);
                }
            }
        }
    }
}

// --- the client's change of character --------------

/// What CSWParty::SetLeader did to the simulation's client party (`client_set_leader`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LeaderSet {
    /// The client party's first character before and after (CSWParty::GetPlayerCharacter).
    pub before: u32,
    pub after: u32,
    /// The slots after (the leader first).
    pub slots: Vec<u32>,
    /// The scripts it ran (k_hen_leadchng on the new leader when the first slot changed).
    pub scripts: Vec<(String, u32)>,
    /// What it asked of the client or of perception that the sim notes and does not carry out, in order.
    pub notes: Vec<String>,
}

/// CSWParty::SetLeader(code) as the client's ChangeCharacter calls it: tsl-party's lift
/// over the simulation's client party (`client_slots`
/// the follow image `ClientFollow` keeps, a fresh one made by the standalone constructor when there is none):
/// -2 the second slot, -3 the first PC, a slot number that slot; the slots rotate until it is first
/// the server's player plays it (CSWSPlayer::SetGameObject: `Party::controlled`), the table's leader is
/// its NPC number, and when the first slot changed k_hen_leadchng runs on it (here after
/// the call, as `Runner::set_party_leader`'s caller runs it). Perception's ranges and visible lists are
/// carried out (`Runner::leader_perception`'s steps, in the standalone flow's order, each logged as a "party:"
/// line, not noted); the client's last target and combat mode are noted (`LeaderSet::notes`), not
/// carried out.
pub fn client_set_leader(runner: &mut Runner, code: i32) -> Answer<LeaderSet> {
    let mut follow = std::mem::take(&mut runner.server.party.client_follow);
    let kept = follow.image.is_some();
    let notes_before = follow.notes.len();
    let before = runner.server.party.client_slots.first().copied().unwrap_or(OBJECT_INVALID);
    let result = (|| {
        let slots: Vec<u32> = runner.server.party.client_slots.clone();
        if follow.image.is_none() {
            follow.image = Some(PartyImage::default());
            let mut env = SimClientParty { runner: &mut *runner, follow: &mut follow };
            cp::construct(&mut env);
        }
        let mut env = SimClientParty { runner: &mut *runner, follow: &mut follow };
        for slot in 0..client_layout::SLOTS {
            let id = slots.get(slot as usize).copied().unwrap_or(OBJECT_INVALID);
            env.party_write(client_layout::slot(slot, client_layout::ID), id);
        }
        let count = slots.len().min(client_layout::SLOTS as usize);
        env.party_write(client_layout::COUNT, count as u32);
        cp::set_leader(&mut env, code)?;
        let after: Vec<u32> = (0..count as i32).map(|slot| env.party_read(client_layout::slot(slot, client_layout::ID))).collect();
        Ok(after)
    })();
    let notes: Vec<String> = follow.notes.drain(notes_before..).collect();
    // The follow image stays only where the follow movement keeps one (`ClientFollow::on`).
    if !kept && !follow.on {
        follow.image = None;
    }
    runner.server.party.client_follow = follow;
    let after_slots = result?;
    runner.server.party.client_slots = after_slots.clone();
    let mut set = LeaderSet { before, after: after_slots.first().copied().unwrap_or(OBJECT_INVALID), slots: after_slots, ..LeaderSet::default() };
    for note in notes {
        // The env's run_script notes "<script> <id>"; SetLeader's one script is k_hen_leadchng.
        let script = note.split_once(' ').filter(|(name, _)| name.as_bytes() == crate::load::LEADER_CHANGE).and_then(|(name, id)| Some((name.to_string(), u32::from_str_radix(id.trim_start_matches("0x"), 16).ok()?)));
        match script {
            Some((name, id)) => {
                let mut lenient = crate::script::Lenient::new(&runner.scripts.defs);
                runner.run_script(name.as_bytes(), id, &mut lenient);
                set.scripts.push((name, id));
            }
            None => set.notes.push(note),
        }
    }
    Ok(set)
}

/// ChangeCharacter's CSWParty::ResetAllFollowData(&position, yaw, 1) at the new leader: resets the
/// live `ClientFollow.image` trail and slot states (`STATE = -1`) when follow movement is active,
/// and runs `position::reset_all_follow_data` on the slot characters.
pub fn reset_all_follow_data(runner: &mut Runner, position: Vec3, yaw: f32) -> Answer<()> {
    if runner.server.party.client_follow.on && runner.server.party.client_follow.image.is_some() {
        let mut follow = std::mem::take(&mut runner.server.party.client_follow);
        let image = {
            let mut env = SimClientParty { runner: &mut *runner, follow: &mut follow };
            reset_image(&mut env, position, yaw, true)
        };
        if image.is_ok() {
            follow.last = Some((position, yaw));
        }
        runner.server.party.client_follow = follow;
        image?;
    }
    run(runner, |w| tsl_party::position::reset_all_follow_data(w, position, yaw))
}

/// ChangeCharacter on the new leader's server creature: ` -> ` = OBJECT_INVALID (a field the
/// sim does not keep: not modelled) and CSWSCreature::RemoveAction(0x3d) (tsl-actions' `remove_action`:
/// the first follow-leader action ClearAction lets go). Whether one went.
pub fn drop_follow_action(runner: &mut Runner, leader: u32) -> bool {
    runner.with_adders(leader, |w| tsl_actions::adders::remove_action(w, leader, tsl_actions::run::FOLLOW_LEADER)).unwrap_or(false)
}

// --- the party selection's placement ----------------------

use tsl_party::selection::{self as sel, SelectionEnv};

/// tsl-party's `SelectionEnv` over the simulation: the client party is the follow image `ClientFollow` keeps; the spawn
/// is the sim's (`Runner::spawn_available_npc`, remembering a creature it made fresh: the client has none
/// for it yet), ComputeSafeLocation the area's with the member's walker, TestDirectLine the area's as the follow
/// movement's (a creature in the way answers -3), `Runner::add_party_member` (which also gives the sim's
/// client party its slot, ranges and follow action at once, as the client does a frame later), ClearAllActions the
/// sim's, the
/// leader's visible list the sim's perception. ResetWayPointData (the clear has reset the path), SetInParty(1, 1)
/// (`add_party_member` set the AI level) and AIUpdate (the sim's next frame runs it) are left to what the sim does.
impl SelectionEnv for SimClientParty<'_> {
    fn spawn_npc(&mut self, npc: i32) -> Answer<u32> {
        let p = &self.runner.server.party;
        let had = p.creature_of_npc(npc).or_else(|| p.npc_objects.get(&npc).copied()).filter(|&c| self.runner.creature_of(c).is_some());
        let id = self.runner.spawn_available_npc(npc, [0.0; 3], [0.0; 3]);
        if had != Some(id) {
            self.follow.fresh.push(id);
        }
        Ok(id)
    }
    fn safe_location(&mut self, spot: Vec3, radius: f32, id: u32) -> Answer<Vec3> {
        let s = &mut self.runner.server;
        let rules = &s.rules;
        let area = s.area.as_mut().ok_or(Left)?;
        let walker = area.creature(ObjectId(id)).map(|c| crate::place::walker(&c.data, rules)).ok_or(Left)?;
        Ok(area.compute_safe_location(spot, radius, &walker, true).ok().flatten().unwrap_or(spot))
    }
    fn client_of(&mut self, member: Handle) -> Answer<Option<Handle>> {
        Ok((!self.follow.fresh.contains(&member)).then_some(member))
    }
    fn area_direct_line(&mut self, walker: Handle, from: Vec3, to: Vec3, radius: f32, height: f32) -> Answer<i32> {
        self.test_direct_line(walker, from, to, radius, height, None)
    }
    fn set_position(&mut self, member: Handle, at: Vec3) -> Answer<()> {
        let area = self.runner.server.area.as_mut().ok_or(Left)?;
        area.set_position(ObjectId(member), at.map(f32::to_bits), true);
        Ok(())
    }
    fn set_orientation(&mut self, member: Handle, orientation: Vec3) -> Answer<()> {
        match self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(member))) {
            Some(Thing::Creature(c)) => {
                c.data.object.set_orientation(orientation.map(f32::to_bits));
                Ok(())
            }
            _ => Err(Left),
        }
    }
    fn add_party_member(&mut self, npc: i32, id: u32) -> Answer<()> {
        if !self.runner.add_party_member(npc, id) {
            self.runner.party_note(format!("party: selection: refused by the table"));
        }
        Ok(())
    }
    fn clear_all_actions(&mut self, member: Handle) -> Answer<()> {
        self.runner.clear_all_actions(member, true);
        let in_slots = self.runner.server.party.client_slots.iter().skip(1).any(|&c| c == member);
        if in_slots && !self.runner.server.state(member).is_some_and(|s| s.actions.has(cp::FOLLOW_ACTION)) {
            use tsl_nwscript::commands::actions::{GROUP_NEW, kind};
            self.runner.queue_mut(member).add(kind::FOLLOW_LEADER, GROUP_NEW, Vec::new());
        }
        Ok(())
    }
    fn reset_way_points(&mut self, _member: Handle) -> Answer<()> {
        Ok(())
    }
    fn server_set_in_party(&mut self, _member: Handle) -> Answer<()> {
        Ok(())
    }
    fn ai_update(&mut self, _member: Handle) -> Answer<()> {
        Ok(())
    }
    fn sees(&mut self, leader: Handle, id: u32) -> Answer<bool> {
        Ok(self.runner.server.state(leader).is_some_and(|s| s.perception.entry(id).is_some()))
    }
    fn add_to_visible_list(&mut self, leader: Handle, id: u32) -> Answer<()> {
        if self.runner.creature_of(leader).is_some() {
            self.runner.server.state_mut(leader).perception.with_self(leader).add(id, true, true, 0, false);
        }
        Ok(())
    }
    fn server_id(&self, member: Handle) -> Answer<u32> {
        Ok(member)
    }
    /// CSWCCreature::SetInParty(1)'s AddCharacter on the client party's slots (the first free one takes the id, its
    /// follow mode -1, the count one more): the next member reads the next slot, as in the engine. The ranges and the
    /// follow action are the sim's `add_party_member`'s.
    fn client_set_in_party(&mut self, client: Handle) -> Answer<()> {
        for slot in 0..client_layout::SLOTS {
            let at = client_layout::slot(slot, client_layout::ID);
            let held = self.party_read(at);
            if held == client {
                return Ok(());
            }
            if held == OBJECT_INVALID {
                self.party_write(at, client);
                self.party_write(client_layout::slot(slot, client_layout::STATE), 0xffff_ffff);
                let count = self.party_read(client_layout::COUNT).wrapping_add(1);
                self.party_write(client_layout::COUNT, count);
                return Ok(());
            }
        }
        Ok(())
    }
}

/// RecaulateFollowPoint over the simulation's client party, before its placement: the slots and the
/// count as the leaves left them (CSWCCreature::SetInParty(0)'s RemoveCharacter moves the ids up: the sim's
/// `client_slots` after `Runner::remove_party_member`), then CSWParty::RecaulateFollowPoint (tsl-party's lift). None
/// when the client party keeps no follow data (`ClientFollow::on` false, or no frame has made its image yet): the
/// viewer then places the members by alone (gui_party.rs).
pub fn selection_begin(runner: &mut Runner) -> Option<Answer<()>> {
    if !runner.server.party.client_follow.on || runner.server.party.client_follow.image.is_none() {
        return None;
    }
    let mut follow = std::mem::take(&mut runner.server.party.client_follow);
    follow.fresh.clear();
    let slots = runner.server.party.client_slots.clone();
    let mut env = SimClientParty { runner: &mut *runner, follow: &mut follow };
    for slot in 0..client_layout::SLOTS {
        let id = slots.get(slot as usize).copied().unwrap_or(OBJECT_INVALID);
        env.party_write(client_layout::slot(slot, client_layout::ID), id);
    }
    env.party_write(client_layout::COUNT, slots.len().min(client_layout::SLOTS as usize) as u32);
    let result = SelectionEnv::recalculate_follow_point(&mut env);
    runner.server.party.client_follow = follow;
    Some(result)
}

/// One new member placed by loop body over the simulation (tsl-party `selection::place_member`, after
/// [`selection_begin`]): the spot from the client party's follow data, the spawn, the safe spot, the line from the
/// leader and its fallback, the position and facing, the join.
pub fn selection_place(runner: &mut Runner, leader: &sel::Leader, npc: i32, k: i32) -> Answer<sel::Placed> {
    let mut follow = std::mem::take(&mut runner.server.party.client_follow);
    let result = {
        let mut env = SimClientParty { runner: &mut *runner, follow: &mut follow };
        sel::place_member(&mut env, leader, npc, k)
    };
    runner.server.party.client_follow = follow;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::Server;
    use tsl_nwscript::commands::globals;
    use tsl_nwscript::nss::Definitions;

    fn runner_with_party_table(kreia_raw: i64, atton_raw: i64) -> Runner {
        let mut server = Server::blank_for_test();
        let mut influence = vec![50i64; 12];
        influence[0] = atton_raw;
        influence[NPC_KREIA as usize] = kreia_raw;
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: String::new(),
            credits: 0,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence,
            ai_state: 0,
            follow_state: 0,
            galaxy_map: None,
            pazaak_cards: Vec::new(),
            pazaak_side_deck: Vec::new(),
            tutorials_shown: Vec::new(),
            last_gui_panel: 0,
            cost_multipliers: Vec::new(),
            journal_sort_order: 0,
            journal: Vec::new(),
            feedback_log: Vec::new(),
            dialogue_log: Vec::new(),
            combat_log: Vec::new(),
        });
        Runner::new(server, Definitions::parse("").unwrap())
    }

    fn call_modify_influence(r: &mut Runner, npc: i32, delta: i32) {
        let _ = r.engine_call("ModifyInfluence", &[Value::Int(npc), Value::Int(delta)], 0);
    }

    fn call_get_influence(r: &mut Runner, npc: i32) -> i32 {
        match r.engine_call("GetInfluence", &[Value::Int(npc)], 0) {
            crate::script::Answer::Push(vals) => match vals.first() {
                Some(Value::Int(v)) => *v,
                other => panic!("unexpected GetInfluence push value: {other:?}"),
            },
            other => panic!("unexpected GetInfluence result: {other:?}"),
        }
    }

    #[test]
    fn kreia_cumulative_influence_pure_balanced_oscillating_legacy_and_other_companions() {
        // 1. Pure positive (+10, +10, +10): raw=80, abs=30 -> effective=80 (exact vanilla).
        let mut r_pos = runner_with_party_table(50, 50);
        for _ in 0..3 {
            call_modify_influence(&mut r_pos, NPC_KREIA, 10);
        }
        assert_eq!(r_pos.server.party.table.as_ref().unwrap().influence[6], 80);
        assert_eq!(globals::get_value_number(&r_pos.server.globals, GLOBAL_KREIA_INF_ABS.as_bytes()).1, 30);
        assert_eq!(call_get_influence(&mut r_pos, NPC_KREIA), 80);

        // 2. Pure negative (-10, -10, -10): raw=20, abs=30 -> effective=20 (exact vanilla).
        let mut r_neg = runner_with_party_table(50, 50);
        for _ in 0..3 {
            call_modify_influence(&mut r_neg, NPC_KREIA, -10);
        }
        assert_eq!(r_neg.server.party.table.as_ref().unwrap().influence[6], 20);
        assert_eq!(globals::get_value_number(&r_neg.server.globals, GLOBAL_KREIA_INF_ABS.as_bytes()).1, 30);
        assert_eq!(call_get_influence(&mut r_neg, NPC_KREIA), 20);

        // 3. Balanced neutral (+10, -10, +10, -10): raw=50, abs=40 -> effective=90 (unlocks high-influence!).
        let mut r_bal = runner_with_party_table(50, 50);
        for d in [10, -10, 10, -10] {
            call_modify_influence(&mut r_bal, NPC_KREIA, d);
        }
        assert_eq!(r_bal.server.party.table.as_ref().unwrap().influence[6], 50);
        assert_eq!(globals::get_value_number(&r_bal.server.globals, GLOBAL_KREIA_INF_ABS.as_bytes()).1, 40);
        assert_eq!(call_get_influence(&mut r_bal, NPC_KREIA), 90);

        // 4. Oscillating negative-leaning (+10, -10, -8, +6, -8): raw=40, abs=42 -> effective=8!
        let mut r_osc = runner_with_party_table(50, 50);
        for d in [10, -10, -8, 6, -8] {
            call_modify_influence(&mut r_osc, NPC_KREIA, d);
        }
        assert_eq!(r_osc.server.party.table.as_ref().unwrap().influence[6], 40);
        assert_eq!(globals::get_value_number(&r_osc.server.globals, GLOBAL_KREIA_INF_ABS.as_bytes()).1, 42);
        assert_eq!(call_get_influence(&mut r_osc, NPC_KREIA), 8);

        // 5. Legacy save credit: pre-existing save with raw=70 & PR_KREIA_INF_ABS=0 loses 10 ->
        //    seeds baseline |70 - 50| = 20, adds 10 -> abs=30, raw=60 -> effective=80!
        let mut r_leg = runner_with_party_table(70, 50);
        assert_eq!(call_get_influence(&mut r_leg, NPC_KREIA), 70);
        call_modify_influence(&mut r_leg, NPC_KREIA, -10);
        assert_eq!(r_leg.server.party.table.as_ref().unwrap().influence[6], 60);
        assert_eq!(globals::get_value_number(&r_leg.server.globals, GLOBAL_KREIA_INF_ABS.as_bytes()).1, 30);
        assert_eq!(call_get_influence(&mut r_leg, NPC_KREIA), 80);

        // 6. Uninitialized `-1` slot first change must NOT seed bogus `|-1 - 50| = 51`!
        let mut r_init = runner_with_party_table(-1, 50);
        assert_eq!(call_get_influence(&mut r_init, NPC_KREIA), -1);
        call_modify_influence(&mut r_init, NPC_KREIA, 8);
        assert_eq!(r_init.server.party.table.as_ref().unwrap().influence[6], 58);
        assert_eq!(globals::get_value_number(&r_init.server.globals, GLOBAL_KREIA_INF_ABS.as_bytes()).1, 8);
        assert_eq!(call_get_influence(&mut r_init, NPC_KREIA), 58);

        // 7. Non-Kreia companions (e.g. Atton = NPC 0) remain strictly vanilla signed raw!
        let mut r_other = runner_with_party_table(50, 50);
        for d in [10, -10, 10, -10] {
            call_modify_influence(&mut r_other, 0, d);
        }
        assert_eq!(r_other.server.party.table.as_ref().unwrap().influence[0], 50);
        assert_eq!(call_get_influence(&mut r_other, 0), 50);
    }

    fn make_test_creature(
        id: u32,
        tag: &[u8],
        classes: &[(u8, u8)],
        abilities: [u8; 6],
        known_powers: usize,
        is_pc: u32,
    ) -> tsl_world::Creature {
        let mut c = tsl_world::Creature::new(ObjectId(id));
        c.object.tag = tag.to_vec();
        c.assigned_pup = u32::MAX;
        c.stats.is_pc = is_pc;
        c.stats.abilities = abilities;
        c.stats.rules.class_count = classes.len().min(2) as u8;
        for (i, &(cid, lvl)) in classes.iter().take(2).enumerate() {
            c.stats.rules.classes[i].class = cid;
            c.stats.rules.classes[i].level = lvl;
            if i == 0 {
                c.stats.rules.classes[i].known[0] = (0..known_powers as i32).collect();
            }
        }
        c
    }

    fn call_ai_style(r: &mut Runner, routine: &str, args: &[Value]) -> i32 {
        let mut obs = crate::script::Lenient::new(&r.scripts.defs);
        match crate::script_ai::answer(r, &mut obs, 0, routine, args) {
            Some(crate::script::Answer::Push(vals)) => match vals.first() {
                Some(Value::Int(v)) => *v,
                None => 0,
                other => panic!("unexpected {routine} push value: {other:?}"),
            },
            other => panic!("unexpected {routine} answer: {other:?}"),
        }
    }

    #[test]
    fn force_caster_jedi_support_default_classifier_matrix() {
        // Retail KOTOR II `aiscripts.2da` row 4 (`Support` / `"Jedi Support"`) is `13` (`0x0d`).
        assert_eq!(NPC_AISTYLE_JEDI_SUPPORT, 13);
        assert_eq!(NPC_AISTYLE_PARTY_SUPPORT, 13);

        // 1. Retail Kreia (`p_kreia`: Jedi Consular L3, STR 10 DEX 16 WIS 16 CHA 12) -> Jedi Support.
        let kreia = ForceCasterAiProfile {
            is_canonical_consular: true,
            classes: [(CLASS_JEDI_CONSULAR, 3), (0xff, 0)],
            is_echo_manipulator: false,
            is_echo_duelist: false,
            str_score: 10,
            dex_score: 16,
            wis_score: 16,
            cha_score: 12,
            known_force_powers: 5,
        };
        assert!(should_default_to_jedi_support(&kreia));
        assert_eq!(
            resolve_default_jedi_support_ai_style(NPC_AISTYLE_UNCONFIGURED, false, &kreia),
            Some(NPC_AISTYLE_JEDI_SUPPORT)
        );

        // 2. Retail Disciple pre-Jedi (Soldier L6) -> false; Consular-trained Disciple -> true.
        let disciple_soldier = ForceCasterAiProfile {
            is_canonical_consular: false,
            classes: [(0, 6), (0xff, 0)],
            is_echo_manipulator: false,
            is_echo_duelist: false,
            str_score: 14,
            dex_score: 16,
            wis_score: 10,
            cha_score: 14,
            known_force_powers: 0,
        };
        assert!(!should_default_to_jedi_support(&disciple_soldier));

        let disciple_consular = ForceCasterAiProfile {
            classes: [(0, 6), (CLASS_JEDI_CONSULAR, 1)],
            known_force_powers: 2,
            ..disciple_soldier
        };
        assert!(should_default_to_jedi_support(&disciple_consular));

        // 3. Jedi Master, Sith Lord, and Undivided Echo Manipulator -> Jedi Support.
        for (classes, is_em) in [
            ([(CLASS_JEDI_CONSULAR, 15), (CLASS_JEDI_MASTER, 1)], false),
            ([(CLASS_JEDI_CONSULAR, 15), (CLASS_SITH_LORD, 1)], false),
            ([(CLASS_JEDI_SENTINEL, 15), (CLASS_JEDI_MASTER, 1)], true),
        ] {
            let p = ForceCasterAiProfile {
                is_canonical_consular: false,
                classes,
                is_echo_manipulator: is_em,
                is_echo_duelist: false,
                str_score: 12,
                dex_score: 14,
                wis_score: 16,
                cha_score: 16,
                known_force_powers: 10,
            };
            assert!(should_default_to_jedi_support(&p), "expected Jedi Support for {classes:?}");
        }

        // 4. Dedicated Force-caster Sentinel -> true; retail DEX-melee Visas Marr -> false.
        let visas_retail = ForceCasterAiProfile {
            is_canonical_consular: false,
            classes: [(CLASS_JEDI_SENTINEL, 6), (0xff, 0)],
            is_echo_manipulator: false,
            is_echo_duelist: false,
            str_score: 12,
            dex_score: 18,
            wis_score: 12,
            cha_score: 15,
            known_force_powers: 5,
        };
        assert!(!should_default_to_jedi_support(&visas_retail));

        let caster_sentinel = ForceCasterAiProfile {
            str_score: 10,
            dex_score: 14,
            wis_score: 20,
            cha_score: 16,
            known_force_powers: 8,
            ..visas_retail
        };
        assert!(should_default_to_jedi_support(&caster_sentinel));

        // 5. Martial hybrids MUST be skipped (Guardian, Weapon Master, Marauder, Echo Duelist,
        //    and heavily martial STR/DEX weapon Consular builds).
        let martial_cases = [
            // Guardian (Handmaiden / Bao-Dur Jedi)
            ForceCasterAiProfile {
                is_canonical_consular: false,
                classes: [(0, 6), (CLASS_JEDI_GUARDIAN, 4)],
                is_echo_manipulator: false,
                is_echo_duelist: false,
                str_score: 16,
                dex_score: 16,
                wis_score: 12,
                cha_score: 12,
                known_force_powers: 3,
            },
            // Consular -> Jedi Weapon Master
            ForceCasterAiProfile {
                is_canonical_consular: false,
                classes: [(CLASS_JEDI_CONSULAR, 15), (CLASS_JEDI_WEAPONMASTER, 3)],
                is_echo_manipulator: false,
                is_echo_duelist: false,
                str_score: 14,
                dex_score: 14,
                wis_score: 16,
                cha_score: 14,
                known_force_powers: 12,
            },
            // Consular -> Sith Marauder
            ForceCasterAiProfile {
                is_canonical_consular: false,
                classes: [(CLASS_JEDI_CONSULAR, 15), (CLASS_SITH_MARAUDER, 3)],
                is_echo_manipulator: false,
                is_echo_duelist: false,
                str_score: 14,
                dex_score: 14,
                wis_score: 16,
                cha_score: 14,
                known_force_powers: 12,
            },
            // Consular -> Echo Duelist
            ForceCasterAiProfile {
                is_canonical_consular: false,
                classes: [(CLASS_JEDI_CONSULAR, 15), (CLASS_JEDI_WEAPONMASTER, 2)],
                is_echo_manipulator: false,
                is_echo_duelist: true,
                str_score: 14,
                dex_score: 16,
                wis_score: 16,
                cha_score: 14,
                known_force_powers: 10,
            },
            // Guardian-primary -> Jedi Master melee hybrid
            ForceCasterAiProfile {
                is_canonical_consular: false,
                classes: [(CLASS_JEDI_GUARDIAN, 15), (CLASS_JEDI_MASTER, 2)],
                is_echo_manipulator: false,
                is_echo_duelist: false,
                str_score: 18,
                dex_score: 14,
                wis_score: 14,
                cha_score: 14,
                known_force_powers: 6,
            },
            // Heavily martial STR weapon Consular hybrid
            ForceCasterAiProfile {
                is_canonical_consular: false,
                classes: [(CLASS_JEDI_CONSULAR, 10), (0xff, 0)],
                is_echo_manipulator: false,
                is_echo_duelist: false,
                str_score: 20,
                dex_score: 14,
                wis_score: 12,
                cha_score: 12,
                known_force_powers: 6,
            },
            // Heavily martial DEX saber/blaster Consular hybrid
            ForceCasterAiProfile {
                is_canonical_consular: false,
                classes: [(CLASS_JEDI_CONSULAR, 10), (0xff, 0)],
                is_echo_manipulator: false,
                is_echo_duelist: false,
                str_score: 10,
                dex_score: 20,
                wis_score: 14,
                cha_score: 12,
                known_force_powers: 6,
            },
            // Heavily martial STR-pumped Soldier/Consular Disciple
            ForceCasterAiProfile {
                is_canonical_consular: false,
                classes: [(0, 6), (CLASS_JEDI_CONSULAR, 2)],
                is_echo_manipulator: false,
                is_echo_duelist: false,
                str_score: 20,
                dex_score: 16,
                wis_score: 10,
                cha_score: 14,
                known_force_powers: 3,
            },
        ];
        for (idx, p) in martial_cases.iter().enumerate() {
            assert!(!should_default_to_jedi_support(p), "martial hybrid case #{idx} must be skipped");
        }

        // 6. Entry #155: un-overridden auto-default Aggressive (9, from CSWGuiScriptSelect
        //    ai_state_fix on loaded saves or pre-Jedi portraits) upgrades cleanly to 13, while
        //    explicit player overrides (including explicit Aggressive 9 or 0) and non-default
        //    configured styles (Ranged 11, Stationary 12, Support 13) are NEVER overwritten.
        assert_eq!(
            resolve_default_jedi_support_ai_style(NPC_AISTYLE_PARTY_AGGRO, false, &kreia),
            Some(NPC_AISTYLE_JEDI_SUPPORT),
            "un-overridden auto-default 9 on Force-caster must upgrade to Jedi Support (13)"
        );
        assert_eq!(
            resolve_default_jedi_support_ai_style(NPC_AISTYLE_PARTY_AGGRO, true, &kreia),
            None,
            "explicit player override to Aggressive (9) must NEVER be clobbered"
        );
        for style in [
            NPC_AISTYLE_PARTY_RANGED,
            NPC_AISTYLE_PARTY_STATIONARY,
            NPC_AISTYLE_PARTY_SUPPORT,
        ] {
            assert_eq!(resolve_default_jedi_support_ai_style(style, false, &kreia), None);
        }
        assert_eq!(
            resolve_default_jedi_support_ai_style(NPC_AISTYLE_UNCONFIGURED, true, &kreia),
            None,
            "explicit override to 0 must never be overwritten"
        );
    }

    #[test]
    fn kreia_and_consular_party_lifecycle_defaults_and_preserves_overrides() {
        use tsl_formats::save::party::Availability;

        let mut r = runner_with_party_table(50, 50);
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let baseitems = b"2DA V2.0\n\n   ModelType BodyVar Container ItemType Stacking BaseAC\n0  0         A       0         0        1        0\n";
        r.server.rules = tsl_world::rules::TableSet::load(1, |name| (name == "baseitems").then(|| baseitems.to_vec()));

        let pc_id = 0x7fff_ffffu32;
        let pc = make_test_creature(pc_id, b"exile", &[(CLASS_JEDI_GUARDIAN, 6)], [16, 14, 12, 12, 14, 10], 2, 1);
        let kreia_id = 0x100u32;
        // Retail p_kreia stats: Str=10, Dex=16, Int=14, Wis=16, Con=12, Cha=12, AIState=0 (unconfigured).
        let kreia = make_test_creature(kreia_id, b"Kreia", &[(CLASS_JEDI_CONSULAR, 3)], [10, 16, 14, 16, 12, 12], 5, 0);
        let disc_id = 0x101u32;
        // Retail p_disciple stats: Soldier L6, Str=14, Dex=16, Int=12, Wis=10, Con=14, Cha=14.
        let disc = make_test_creature(disc_id, b"Disciple", &[(0, 6)], [14, 16, 12, 10, 14, 14], 0, 0);
        let enemy_id = 0x102u32;
        // Hostile non-party Sith Consular in area must NEVER be mutated by party default AI.
        let mut enemy = make_test_creature(enemy_id, b"sith_cons", &[(CLASS_JEDI_CONSULAR, 10)], [10, 14, 14, 18, 12, 16], 8, 0);
        enemy.stats.faction = 1;

        for c in [pc, kreia, disc, enemy] {
            let cid = c.object.id;
            area.objects.insert(cid, Thing::Creature(Box::new(crate::area::Creature {
                data: c,
                pathfind: tsl_walkmesh::Walker::new(cid.0, 0.4, 0.4, 1.8),
            })));
            area.list.push(cid);
        }
        r.server.area = Some(area);
        let table = r.server.party.table.as_mut().unwrap();
        table.npcs = vec![Availability { available: false, selectable: true }; 12];
        table.npcs[NPC_KREIA as usize].available = true;
        table.npcs[11].available = true; // Disciple
        r.server.party.creatures = vec![pc_id];
        r.server.party.npcs = vec![-1];
        r.server.party.client_slots = vec![pc_id];
        r.server.party.npc_objects.insert(NPC_KREIA, kreia_id);
        r.server.party.npc_objects.insert(11, disc_id);

        let globals_before = (
            globals::count(&r.server.globals, globals::KIND_NUMBER),
            r.server.globals.extended.len(),
        );

        // 1. Kreia joins party unconfigured (0) -> immediately defaults to Jedi Support (13)!
        assert!(r.add_party_member(NPC_KREIA, kreia_id));
        assert_eq!(r.creature_of(kreia_id).unwrap().data.stats.ai_state, NPC_AISTYLE_JEDI_SUPPORT);
        assert_eq!(call_ai_style(&mut r, "GetNPCAIStyle", &[Value::Object(kreia_id)]), i32::from(NPC_AISTYLE_JEDI_SUPPORT));

        // 2. Entry #155: un-overridden auto-default Aggressive (9, LocalBool 159 == 0 -- e.g.
        //    live hot-reloaded save where CSWGuiScriptSelect previously auto-fixed 0 -> 9)
        //    upgrades cleanly to Jedi Support (13) on load_party/ensure_default_jedi_support_ai!
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(kreia_id)) {
            c.data.stats.ai_state = NPC_AISTYLE_PARTY_AGGRO;
        }
        assert!(ensure_default_jedi_support_ai(&mut r, kreia_id));
        assert_eq!(r.creature_of(kreia_id).unwrap().data.stats.ai_state, NPC_AISTYLE_JEDI_SUPPORT);

        // 2b. Explicit player HUD dropdown override (`Effect::SetAiState(9)` -> sets ai_state=9 +
        //     `mark_explicit_ai_style_override` latching LocalBool 159 = 1) survives remove-to-base,
        //     reload, load_party, re-join, and frame-1 HUD without ever being clobbered back to 13!
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(kreia_id)) {
            c.data.stats.ai_state = NPC_AISTYLE_PARTY_AGGRO;
        }
        mark_explicit_ai_style_override(&mut r, kreia_id);
        assert!(r.remove_party_member(NPC_KREIA, true));
        assert_eq!(r.server.party.npc_saved.get(&NPC_KREIA).unwrap().0.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);
        let (mut reloaded_k, reloaded_vars) = r.server.load_npc_creature(NPC_KREIA).unwrap();
        assert!(!apply_default_jedi_support_ai_to_creature(
            &mut reloaded_k,
            reloaded_vars.as_ref(),
            Some(NPC_KREIA),
            0,
            false
        ));
        assert_eq!(reloaded_k.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);
        let kreia2_id = 0x200u32;
        reloaded_k.object.id = ObjectId(kreia2_id);
        r.server.register_creature(reloaded_k, reloaded_vars);
        r.server.party.npc_objects.insert(NPC_KREIA, kreia2_id);
        assert!(r.add_party_member(NPC_KREIA, kreia2_id));
        assert_eq!(r.creature_of(kreia2_id).unwrap().data.stats.ai_state, NPC_AISTYLE_PARTY_AGGRO);
        assert!(!ensure_default_jedi_support_ai(&mut r, kreia2_id));
        assert_eq!(call_ai_style(&mut r, "GetNPCAIStyle", &[Value::Object(kreia2_id)]), i32::from(NPC_AISTYLE_PARTY_AGGRO));

        // 3. Explicit SetNPCAIStyle(kreia, 0) override persists via SWVarTable across remove/reload/re-join!
        let _ = call_ai_style(&mut r, "SetNPCAIStyle", &[Value::Object(kreia2_id), Value::Int(0)]);
        assert_eq!(call_ai_style(&mut r, "GetNPCAIStyle", &[Value::Object(kreia2_id)]), 0);
        assert!(r.remove_party_member(NPC_KREIA, true));
        let (reloaded_k3, vars_k3) = r.server.load_npc_creature(NPC_KREIA).unwrap();
        let kreia3_id = 0x201u32;
        let mut k3 = reloaded_k3;
        k3.object.id = ObjectId(kreia3_id);
        r.server.register_creature(k3, vars_k3);
        r.server.party.npc_objects.insert(NPC_KREIA, kreia3_id);
        assert!(r.add_party_member(NPC_KREIA, kreia3_id));
        assert_eq!(r.creature_of(kreia3_id).unwrap().data.stats.ai_state, 0);
        assert_eq!(call_ai_style(&mut r, "GetNPCAIStyle", &[Value::Object(kreia3_id)]), 0);

        // 4. Disciple joins as Soldier L6 -> stays 0; even after CSWGuiScriptSelect auto-fixes
        //    0 -> 9 without setting LocalBool 159, retraining into Jedi Consular upgrades 9 -> 13!
        assert!(r.add_party_member(11, disc_id));
        assert_eq!(r.creature_of(disc_id).unwrap().data.stats.ai_state, 0);
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(disc_id)) {
            c.data.stats.ai_state = NPC_AISTYLE_PARTY_AGGRO; // simulated frame-1 auto-fix while Soldier
        }
        assert_eq!(call_ai_style(&mut r, "GetNPCAIStyle", &[Value::Object(disc_id)]), i32::from(NPC_AISTYLE_PARTY_AGGRO));
        if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(disc_id)) {
            c.data.stats.rules.class_count = 2;
            c.data.stats.rules.classes[1].class = CLASS_JEDI_CONSULAR;
            c.data.stats.rules.classes[1].level = 1;
        }
        assert_eq!(call_ai_style(&mut r, "GetNPCAIStyle", &[Value::Object(disc_id)]), i32::from(NPC_AISTYLE_JEDI_SUPPORT));
        assert_eq!(r.creature_of(disc_id).unwrap().data.stats.ai_state, NPC_AISTYLE_JEDI_SUPPORT);

        // 5. Non-party hostile Consular NPC in area is NEVER mutated!
        assert_eq!(call_ai_style(&mut r, "GetNPCAIStyle", &[Value::Object(enemy_id)]), 0);
        assert_eq!(r.creature_of(enemy_id).unwrap().data.stats.ai_state, 0);

        // 6. Classic vanilla mode leaves Kreia untouched (0) on fresh join.
        let mut r_van = runner_with_party_table(50, 50);
        r_van.server.classic_vanilla_only = true;
        let mut c_van = make_test_creature(0x300, b"Kreia", &[(CLASS_JEDI_CONSULAR, 3)], [10, 16, 14, 16, 12, 12], 5, 0);
        assert!(!apply_default_jedi_support_ai_to_creature(&mut c_van, None, Some(NPC_KREIA), 0, true));
        assert_eq!(c_van.stats.ai_state, 0);

        // 7. Zero new GLOBALVARS.res slots consumed (neither vanilla nor extended)!
        assert_eq!(
            (
                globals::count(&r.server.globals, globals::KIND_NUMBER),
                r.server.globals.extended.len(),
            ),
            globals_before
        );
    }
}
