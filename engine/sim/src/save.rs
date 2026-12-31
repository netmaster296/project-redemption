//! The simulation written as a saved game: what CServerExoAppInternal::SaveGame and
//! the steps runs write, from tsl-sim's own state instead of a loaded save's
//!
//! `Server::save_game` fills a `SavedGame` (tsl-world's, loaded from the save the game stands
//! on: its other modules' states, its carried files) from the server:
//!
//! - the module the party is in, and every module it left (`Server::visited`, the states
//! kept): each one's GIT from the area's objects in the area's list order (the
//! savers are tsl-world's `save::git`, the ones the runtime `areas = replace` writes), its
//! module.ifo with the ids, the clock, the module's variables and the player
//! - the party's members (`availnpcN.utc`, `availpupN.utc`) and items (`inventory.res`)
//! - GLOBALVARS.res from the globals, PARTYTABLE.res from the party table and the journal.
//!
//! What the savers hold in a loaded struct's *carried* fields ( "What is carried
//! not modelled") is refreshed from the simulation where it models the value: the object state's
//! script variables (SWVarTable) and whether the action queue is empty, a creature's hit and
//! Force points, saving throws and armour class (`Creature::rules_values`: tsl-rules over the
//! creature), the module's variables and the player's id. Objects the simulation made after the
//! module loaded (an encounter's creatures, a dropped item) get an entry of their own with the
//! state a new object has.
//!
//! Not written from the simulation: effects (EffectList), a non-empty action queue, the AI
//! event queue (EventQueue), the area's own variables, the combat round and follow info, an
//! item's cost: they come from the loaded struct's, or are empty for a new object.

use std::collections::HashMap;

use tsl_formats::ResType;
use tsl_world::git::{Git, Resources};
use tsl_world::loc::Talk;
use tsl_world::rules::Rules;
use tsl_world::save::game::{Entry, Member, ModuleState, SavedGame, restype};
use tsl_world::save::git::{LISTS, sw_var_table};
use tsl_world::save::globals::GlobalTable;
use tsl_world::save::gff::{F, Out, write_gff};
use tsl_world::save::party::{JournalEntry, PartyTable};
use tsl_world::{Creature as WorldCreature, ObjectId, ObjectIds};

use crate::area::Thing;
use crate::clock::WorldTimer;
use crate::server::{MODULE_ID, Module, Server, SimArea, State};

/// The single player's community name the game writes into Mod_PlayerList (the client's own
/// name in its BNCS: the string table's answer for a missing entry).
pub const PLAYER_COMMUNITY_NAME: &[u8] = b"Bad StrRef";

/// What a save wrote, for the line the viewer prints.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// The module the party is in.
    pub module: String,
    /// The modules it left, whose states were written from the simulation.
    pub left: Vec<String>,
    /// Objects written into the current module's GIT, by kind (creatures, items, doors,
    /// triggers, encounters, waypoints, sounds, placeables, stores, areas of effect).
    pub objects: [usize; 10],
    pub members: usize,
    pub items: usize,
    pub globals: usize,
    pub journal: usize,
    /// Why a module's state couldn't be written.
    pub skipped: Vec<String>,
    /// repute.fac was written from the simulation's factions (a GAMEINPROGRESS without one).
    pub repute: bool,
    /// pc.utc (GAMEINPROGRESS:PC) was written from the player's own character the simulation kept at SwitchPlayerCharacter.
    pub pc_file: bool,
}

/// An object of a GIT list: its id, and the creature when it is one.
type Listed<'a> = (ObjectId, Option<&'a WorldCreature>);

/// A field replaced where it is, else added.
fn set(out: &mut Out, label: &str, f: F) {
    match out.fields.iter_mut().find(|(l, _)| tsl_world::save::gff::eq_label16(l, label)) {
        Some((_, old)) => *old = f,
        None => out.push(label, f),
    }
}

/// Lazily resolves a module's `ResMan` only if a saved `Situation` needs raw `.ncs` bytecode,
/// avoiding redundant `chitin.key` opens for every visited module on save/autosave.
struct LazyModuleRes<'a> {
    game: &'a std::path::Path,
    module_name: &'a str,
    current_name: &'a str,
    current: &'a tsl_resman::ResMan,
    loaded: std::cell::OnceCell<Option<tsl_resman::ResMan>>,
}

impl<'a> LazyModuleRes<'a> {
    fn new(server: &'a Server, module_name: &'a str) -> Self {
        Self {
            game: &server.game,
            module_name,
            current_name: &server.module.name,
            current: &server.resman,
            loaded: std::cell::OnceCell::new(),
        }
    }

    fn get(&self) -> &tsl_resman::ResMan {
        if self.module_name.eq_ignore_ascii_case(self.current_name) {
            return self.current;
        }
        self.loaded
            .get_or_init(|| crate::server::module_resources(self.game, self.module_name).ok())
            .as_ref()
            .unwrap_or(self.current)
    }
}

/// Encodes a `Situation` (both `ActionDoCommand` and `EventQueue` timed events) into a GFF struct,
/// resolving raw `.ncs` bytecode from `resman` when `sit.code` is `None`.
fn write_situation(sit: &crate::events::Situation, resman: &LazyModuleRes<'_>, out: &mut Out) -> bool {
    let owned_code: Vec<u8>;
    let code: &[u8] = match sit.code.as_deref() {
        Some(c) => c,
        None => match resman.get().read(&sit.script, ResType(2010)).ok().flatten() {
            Some(bytes) if bytes.len() >= tsl_nwscript::ncs::CODE_START => {
                owned_code = bytes[tsl_nwscript::ncs::CODE_START..].to_vec();
                &owned_code
            }
            _ => return false,
        },
    };
    let ip = sit.action.resume_at.saturating_sub(tsl_nwscript::ncs::CODE_START) as u32;
    out.int("CodeSize", code.len() as u32);
    out.void("Code", code);
    out.int("InstructionPtr", ip);
    out.string("Name", sit.script.as_bytes());
    let mut stack_entries = Vec::with_capacity(sit.action.stack.len());
    for v in &sit.action.stack {
        let mut elem = Out::new(0);
        match v {
            tsl_nwscript::vm::Value::Int(i) => {
                elem.byte("Type", 3);
                elem.int("Value", *i as u32);
            }
            tsl_nwscript::vm::Value::Float(f) => {
                elem.byte("Type", 4);
                elem.float("Value", f.to_bits());
            }
            tsl_nwscript::vm::Value::String(s) => {
                elem.byte("Type", 5);
                elem.string("Value", s.as_bytes());
            }
            tsl_nwscript::vm::Value::Object(o) => {
                elem.byte("Type", 6);
                elem.dword("Value", *o);
            }
            // Engine structs cannot be serialized into a standalone GFF stack frame.
            tsl_nwscript::vm::Value::Engine(..) => return false,
        }
        stack_entries.push(elem);
    }
    let stack_len = stack_entries.len() as u32;
    out.int("StackSize", stack_len);
    let mut stack = Out::new(3);
    stack.int("TotalSize", stack_len);
    stack.int("BasePointer", sit.action.bp as u32);
    if !stack_entries.is_empty() {
        stack.list("Stack", stack_entries);
    }
    out.structure("Stack", stack);
    true
}

/// The object state SaveObjectState writes (EffectList, VarTable, SWVarTable, ActionList,
/// Commandable) refreshed in a carried struct from the simulation's state for the object.
fn patch_state(entry: &mut Out, st: Option<&State>, resman: &LazyModuleRes<'_>, new: bool, effects: bool) {
    if new {
        if effects {
            entry.list("EffectList", Vec::new());
        }
        entry.list("VarTable", Vec::new());
        entry.structure("SWVarTable", sw_var_table(&[0; 52]));
        entry.list("ActionList", Vec::new());
        entry.byte("Commandable", 1);
    }
    if let Some(st) = st {
        if entry.get("SWVarTable").is_some() {
            set(entry, "SWVarTable", F::Struct(sw_var_table(&st.locals)));
        }
        if entry.get("Commandable").is_some() {
            set(entry, "Commandable", F::Value(tsl_world::gff::BYTE, st.commandable as u32));
        }
        // Always overwrite ActionList when present (writing an empty list when the queue has
        // drained so completed actions from a prior save never resurrect on reload).
        if entry.get("ActionList").is_some() {
            if st.actions.nodes.is_empty() {
                set(entry, "ActionList", F::List(Vec::new()));
            } else {
                use crate::actions::Param;
                use tsl_objects::actions::{ActionNode, Value, param};
                struct SaveVm<'a, 'r>(&'a LazyModuleRes<'r>);
                impl tsl_objects::action_gff::Situations<Option<Box<crate::events::Situation>>> for SaveVm<'_, '_> {
                    fn load(&mut self, _: &dyn tsl_world::gff::Reader, _: u32) -> Option<Box<crate::events::Situation>> {
                        None
                    }
                    fn save(&mut self, sit: &Option<Box<crate::events::Situation>>, out: &mut Out) {
                        let Some(sit) = sit.as_deref() else { return };
                        let _ = write_situation(sit, self.0, out);
                    }
                }
                let mut queue: std::collections::VecDeque<ActionNode<Option<Box<crate::events::Situation>>>> =
                    std::collections::VecDeque::new();
                let mut groups = tsl_objects::actions::Groups::default();
                for n in &st.actions.nodes {
                    let mut args = Vec::with_capacity(n.params.len());
                    let mut ok = true;
                    for p in &n.params {
                        match p {
                            Param::Int(v) => args.push((param::INT, Value::Word(*v as u32))),
                            Param::Float(v) => args.push((param::FLOAT, Value::Word(v.to_bits()))),
                            Param::Object(v) => args.push((param::OBJECT, Value::Word(*v))),
                            Param::String(s) => args.push((param::STRING, Value::Text(s.clone()))),
                            Param::Situation(s) => {
                                let mut probe = Out::new(0);
                                if write_situation(s, resman, &mut probe) {
                                    args.push((param::SITUATION, Value::Situation(Some(s.clone()))));
                                } else {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                    }
                    if ok {
                        tsl_objects::actions::add_action(&mut groups, &mut queue, n.kind, n.group, args);
                    }
                }
                let mut tmp = Out::new(0);
                if !queue.is_empty()
                    && tsl_objects::action_gff::save_action_list(&queue, &mut SaveVm(resman), &mut tmp).is_ok()
                    && let Some(field) = tmp.get("ActionList").cloned()
                {
                    set(entry, "ActionList", field);
                } else {
                    set(entry, "ActionList", F::List(Vec::new()));
                }
            }
        }
    }
}

/// A creature's carried struct refreshed: the object state, and the values the rules work out
/// (`Creature::rules_values`).
fn patch_creature(entry: &mut Out, c: &WorldCreature, st: Option<&State>, resman: &LazyModuleRes<'_>, rules: &dyn Rules, new: bool) {
    // The saving throws, armour class and maximums as the rules work them out over the world's
    // creature, which holds what the game's does after a load - its equipped items' properties'
    // effects, its saved effects through their handlers ( "The loaded creatures
    // against the saves": every test save's creatures give the numbers the engine wrote) - and what
    // the simulation changed since; a value the rules leave out stays the loaded struct's. The
    // current points are the simulation's own, taken from that maximum (SaveStats: current less
    // the maximum's excess over the base).
    let computed = c.rules_values(rules);
    for (label, f) in computed.fields.iter() {
        set(entry, label, f.clone());
    }
    let short = |e: &Out, label: &str| e.value(label).map(|v| v as u16 as i16);
    let current = c.object.current_hp as u16 as i16;
    let base_max = c.object.max_hp as u16 as i16;
    if let Some(max) = short(entry, "MaxHitPoints") {
        set(entry, "CurrentHitPoints", F::Value(tsl_world::gff::SHORT, current.wrapping_sub(max.wrapping_sub(base_max)) as u16 as u32));
        set(entry, "PregameCurrent", F::Value(tsl_world::gff::SHORT, current as u16 as u32));
    }
    if let Some(max) = short(entry, "MaxForcePoints") {
        let (force, base) = (c.stats.rules.current_force_points, c.stats.force_points as i16);
        set(entry, "CurrentForce", F::Value(tsl_world::gff::SHORT, force.wrapping_sub(max.wrapping_sub(base)) as u16 as u32));
    }
    // Persist the creature's current looping/posed animation (e.g. bar-seated `0x28b9`/`0x28ba`,
    // meditating, dancing) instead of leaving stale template `10000` (`PAUSE`) across saves.
    set(entry, "Animation", F::Value(tsl_world::gff::INT, c.object.animation));
    patch_state(entry, st, resman, new, true);
}

/// An area's objects by kind, in the area's list order (the order SaveGIT files them in), the
/// party's creatures left out (the party table and the avail files hold them).
fn collect(area: &SimArea, skip: &dyn Fn(&WorldCreature) -> bool) -> Git {
    let mut git = Git::default();
    for thing in area.things() {
        match thing {
            Thing::Creature(c) if !skip(&c.data) => git.creatures.push(c.data.clone()),
            Thing::Creature(_) => {}
            Thing::Item(o) => git.items.push((**o).clone()),
            Thing::Door(o) => git.doors.push((**o).clone()),
            Thing::Trigger(o) => git.triggers.push((**o).clone()),
            Thing::Encounter(o) => git.encounters.push((**o).clone()),
            Thing::Waypoint(o) => git.waypoints.push((**o).clone()),
            Thing::Sound(o) => git.sounds.push((**o).clone()),
            Thing::Placeable(o) => git.placeables.push((**o).clone()),
            Thing::Store(o) => git.stores.push((**o).clone()),
            Thing::AreaOfEffect(o) => git.area_effects.push((**o).clone()),
        }
    }
    git
}

/// The GIT's list `label` with an entry for each object: the loaded one (by ObjectId) refreshed,
/// or a new one.
fn refresh_list(top: &mut Out, label: &str, struct_id: u32, objects: &[Listed], states: &HashMap<u32, State>, resman: &LazyModuleRes<'_>, rules: &dyn Rules, has_state: bool) {
    let old: HashMap<u32, &Out> = match top.get(label) {
        Some(F::List(l)) => l.iter().filter_map(|e| Some((e.value("ObjectId")?, e))).collect(),
        _ => HashMap::new(),
    };
    let mut new = Vec::with_capacity(objects.len());
    for &(id, creature) in objects {
        let (mut e, fresh) = match old.get(&id.0) {
            Some(e) => ((*e).clone(), false),
            None => {
                let mut e = Out::new(struct_id);
                e.dword("ObjectId", id.0);
                (e, true)
            }
        };
        match creature {
            Some(c) => patch_creature(&mut e, c, states.get(&id.0), resman, rules, fresh),
            None => patch_state(&mut e, states.get(&id.0), resman, fresh, has_state),
        }
        new.push(e);
    }
    set(top, label, F::List(new));
}

/// The module's variables (VarTable, SWVarTable) in a top-level struct.
fn patch_module_vars(top: &mut Out, st: Option<&State>) {
    if top.get("VarTable").is_none() {
        top.list("VarTable", Vec::new());
    }
    match st {
        Some(st) => set(top, "SWVarTable", F::Struct(sw_var_table(&st.locals))),
        None if top.get("SWVarTable").is_none() => top.structure("SWVarTable", sw_var_table(&[0; 52])),
        None => {}
    }
}

/// What a module's state is filled from.
struct Source<'a> {
    module: &'a Module,
    area: &'a SimArea,
    header: &'a tsl_world::Area,
    states: &'a HashMap<u32, State>,
    ids: ObjectIds,
    /// The party's creatures: the player first.
    party: &'a [u32],
    /// The clock and effect counter, for the module the party is in.
    now: Option<(&'a WorldTimer, u64)>,
    /// The custom tokens Module.ifo's Mod_Tokens gets: the talk table's for the module the party
    /// is in, what leaving it kept for a module left (`Stash::tokens`).
    tokens: &'a [(u32, Vec<u8>)],
    /// The area's explored fog-of-war grid (CSWSAreaMap::GetMapData / SaveMaps).
    area_map: Option<&'a tsl_world::save::git::AreaMapData>,
    /// Live timed AI events to persist into module.ifo's `EventQueue`.
    events: &'a crate::events::Queue,
}

impl Server {
    /// The state of a module the save has none of: its three files from the module's own
    /// resources, loaded as a saved state's are (`ModuleState::from_entries`).
    fn template_state(&self, name: &str, res: &dyn Resources, talk: &dyn Talk) -> Result<ModuleState, String> {
        let fresh;
        let resman = if name.eq_ignore_ascii_case(&self.module.name) {
            &self.resman
        } else {
            fresh = crate::server::module_resources(&self.game, name)?;
            &fresh
        };
        let read = |n: &str, t: u16| resman.read(n, ResType(t)).ok().flatten();
        let ifo = read("module", restype::IFO).ok_or_else(|| format!("{name}: no module.ifo"))?;
        let file = tsl_world::gff::File::new(&ifo).ok_or_else(|| format!("{name}: module.ifo isn't a GFF"))?;
        let area = tsl_world::gff::Reader::list(&file, 0, b"Mod_Area_list")
            .and_then(|l| tsl_world::gff::Reader::list_element(&file, &l, 0))
            // Area_Name is a CResRef field (module.ifo's Mod_Area_list): read as text it came back empty, and the base
            // had no ARE and a GIT named "".
            .map(|e| {
                let name = tsl_world::gff::Reader::resref(&file, e, b"Area_Name", [0; 16]).1;
                String::from_utf8_lossy(&name[..name.iter().position(|&c| c == 0).unwrap_or(16)]).to_ascii_lowercase()
            })
            .ok_or_else(|| format!("{name}: module.ifo names no area"))?;
        let are = read(&area, restype::ARE);
        // The module's CameraList and AreaProperties go into the base GIT: SavePlaceableCameras writes
        // CameraList and SaveProperties writes AreaProperties into every GIT the engine saves; carrying
        // both preserves placed conversation cameras and area music/ambience on the first save.
        let mut base = Out::new(u32::MAX);
        if let Some((_, raw)) = read(&area, restype::GIT).and_then(|g| tsl_world::save::gff::read_raw(&g)) {
            for keep in ["CameraList", "AreaProperties"] {
                if let Some((_, field)) = raw.fields.iter().find(|(label, _)| label == keep) {
                    base.push(keep, field.clone());
                }
            }
        }
        let mut entries: Vec<Entry> = vec![(area.clone(), restype::GIT, write_gff(b"GIT ", &base))];
        if let Some(are) = are {
            entries.push((area, restype::ARE, are));
        }
        entries.push(("Module".to_string(), restype::IFO, ifo));
        ModuleState::from_entries(name, &entries, tsl_world::save::env::build_now(), res, talk, &self.rules).ok_or_else(|| format!("{name}: the module's files didn't load"))
    }

    /// Recovers AreaProperties music/ambience from a module's base `.git` when a loaded save's
    /// `ModuleState` has all-zero `AreaSound` (from saves written before `template_state` copied
    /// `AreaProperties`).
    fn heal_zero_area_sound(&self, name: &str, state: &mut ModuleState) {
        if state.sound != tsl_world::save::git::AreaSound::default() {
            return;
        }
        let fresh;
        let resman = if name.eq_ignore_ascii_case(&self.module.name) {
            &self.resman
        } else {
            let Ok(r) = crate::server::module_resources(&self.game, name) else { return };
            fresh = r;
            &fresh
        };
        let Some(bytes) = resman.read(&state.area_name, ResType(restype::GIT)).ok().flatten() else { return };
        let Some(file) = tsl_world::gff::File::new(&bytes) else { return };
        let mut dummy = tsl_world::Area::new(tsl_world::INVALID);
        let mut sound = tsl_world::save::git::AreaSound::default();
        if tsl_world::save::git::load_properties(&mut dummy, &mut sound, &file, 0) {
            state.sound = sound;
        }
    }

    /// The base a module's state is made from: the save's own (`saved.module`, or its
    /// SAVEGAME.sav entry), else the module's templates.
    fn state_base(&self, saved: &mut SavedGame, name: &str, res: &dyn Resources, talk: &dyn Talk) -> Result<ModuleState, String> {
        let mut state = if saved.module.as_ref().is_some_and(|m| m.name.eq_ignore_ascii_case(name)) {
            // The save's current module state is replaced by this one: take it.
            saved.module.take().ok_or_else(|| "no state".to_string())?
        } else if let Some(i) = saved.states.iter().position(|m| m.name.eq_ignore_ascii_case(name)) {
            saved.states.remove(i)
        } else if let Some(e) = saved.in_progress.iter().find(|e| e.1 == restype::SAV && e.0.eq_ignore_ascii_case(name))
            && let Some(state) = ModuleState::load(&e.0, &e.2, res, talk, &self.rules)
        {
            state
        } else {
            return self.template_state(name, res, talk);
        };
        self.heal_zero_area_sound(name, &mut state);
        Ok(state)
    }

    /// A module's state filled from a simulation's area.
    fn fill(&self, state: &mut ModuleState, s: &Source, pc: Option<&WorldCreature>) {
        let rules: &dyn Rules = &self.rules;
        // Lazily resolve the target module's own ResMan only when saving a visited/stashed module's
        // bytecode-less `ActionDoCommand` / `EventQueue` situations (avoids reopening `chitin.key`
        // for every visited module on save/autosave!).
        let mod_resman_holder = LazyModuleRes::new(self, &s.module.name);
        let mod_resman = &mod_resman_holder;
        let is_party = |c: &WorldCreature| c.party_member != 0 || c.stats.is_pc != 0 || s.party.contains(&c.object.id.0);
        let git = collect(s.area, &is_party);
        // The GIT as loaded, refreshed: the lists' entries, one per object of the area.
        let mut raw = std::mem::take(&mut state.git_raw);
        let ids = |v: Vec<ObjectId>| v.into_iter().map(|id| (id, None)).collect::<Vec<_>>();
        let creatures: Vec<Listed> = git.creatures.iter().map(|c| (c.object.id, Some(c))).collect();
        let lists: [(usize, Vec<Listed>); 10] = [
            (0, creatures),
            (1, ids(git.items.iter().map(|o| o.object.id).collect())),
            (2, ids(git.doors.iter().map(|o| o.object.id).collect())),
            (3, ids(git.triggers.iter().map(|o| o.object.id).collect())),
            (4, ids(git.encounters.iter().map(|o| o.object.id).collect())),
            (5, ids(git.waypoints.iter().map(|o| o.object.id).collect())),
            (6, ids(git.sounds.iter().map(|o| o.object.id).collect())),
            (7, ids(git.placeables.iter().map(|o| o.object.id).collect())),
            (8, ids(git.stores.iter().map(|o| o.object.id).collect())),
            (9, ids(git.area_effects.iter().map(|o| o.object.id).collect())),
        ];
        for (i, objects) in &lists {
            let (label, struct_id) = LISTS[*i];
            // The savers of triggers, waypoints and sounds write no effect list (the game's files
            // have none in them; they do have the variables and the action list).
            refresh_list(&mut raw, label, struct_id, objects, s.states, mod_resman, rules, !matches!(*i, 3 | 5 | 6));
        }
        state.git_raw = raw;
        state.git = git;
        state.listed = true;
        if let Some(map) = s.area_map.filter(|m| !m.data.is_empty()) {
            state.area_map = Some(map.clone());
        }
        // SaveClassInfo writes a PC's level-up records (LvlStatList) only while the party table's is -1
        // that is, while the player plays its own character: the table decides, not the struct the player was loaded from
        // (a new game's first save has none to carry, and the maximum hit points a PC works out come from those records).
        state.level_records = Some(self.party.table.as_ref().is_none_or(|t| t.controlled_npc == -1));
        // The area's header fields SaveProperties and SaveGIT write.
        let (a, h) = (&mut state.area, s.header);
        a.unescapable = h.unescapable;
        a.restrict_mode = h.restrict_mode;
        a.stealth_xp_max = h.stealth_xp_max;
        a.stealth_xp_current = h.stealth_xp_current;
        a.stealth_xp_loss = h.stealth_xp_loss;
        a.stealth_xp_enabled = h.stealth_xp_enabled;
        a.trans_pending = h.trans_pending;
        a.trans_pend_next = h.trans_pend_next;
        a.trans_pend_current = h.trans_pend_current;
        a.current_weather = h.current_weather;
        a.weather_started = h.weather_started;
        a.disable_transit = h.disable_transit;
        // module.ifo: the object counters, the area's id, and for the module the party is in
        // the clock (SaveModuleIFOStart reads the world timer) and the effect counter.
        state.info.ids = s.ids;
        // SaveModuleIFOStart's Mod_Tokens (tsl-world's `ifo_tokens`: those numbered above 9).
        state.info.tokens = s.tokens.to_vec();
        if let Some(area) = state.info.areas.first_mut() {
            area.1 = s.header.id;
        }
        if let Some((clock, effects)) = s.now {
            if let Some(t) = clock.now() {
                state.info.start_minute = t.minute as u16;
                state.info.start_second = t.second as u16;
                state.info.start_millisecond = t.millisecond as u16;
            }
            // The game is paused when the save is made (the save screen pauses the world
            // timer, which records the time it stopped at in /): GetWorldTime's answer.
            let (day, time) = clock.world_time().unwrap_or((clock.paused_day, clock.paused_time));
            state.info.pause_day = day;
            state.info.pause_time = time;
            state.info.effect_next_id = effects;
        }
        // The module's variables, live EventQueue, and the player (Mod_PlayerList's first creature).
        let mut ifo = std::mem::take(&mut state.ifo_raw);
        patch_module_vars(&mut ifo, s.states.get(&MODULE_ID));
        // Always overwrite EventQueue with live TIMED_EVENT situations so already-fired timers
        // from an earlier save never resurrect on reload and newly queued DelayCommand/AssignCommand
        // continuations persist.
        let mut ev_list = Vec::new();
        for ev in &s.events.events {
            if ev.kind != crate::events::kind::TIMED_EVENT {
                continue;
            }
            let crate::events::Data::Situation(sit) = &ev.data else { continue };
            let mut data = Out::new(0);
            if !write_situation(sit, mod_resman, &mut data) {
                continue;
            }
            let mut rec = Out::new(0);
            rec.dword("Day", ev.day);
            rec.dword("Time", ev.time);
            rec.dword("ObjectId", ev.object);
            rec.dword("CallerId", ev.caller);
            rec.dword("EventId", ev.kind);
            rec.structure("EventData", data);
            ev_list.push(rec);
        }
        set(&mut ifo, "EventQueue", F::List(ev_list));
        if let Some(pc) = pc {
            // A module the save holds no player for (a new game's first save, a module from its
            // templates): Mod_CommntyName is the player's name, which on the plain exe
            // is the one its client sent in its BNCS, "Bad StrRef" (the 15
            // library saves whose module state holds a player list all have it).
            let community = state.players.first().map_or_else(|| PLAYER_COMMUNITY_NAME.to_vec(), |p| p.0.clone());
            let primary = state.players.first().map_or(1, |p| p.1);
            let pc_state = s.states.get(&pc.object.id.0);
            let mut entries = match ifo.get("Mod_PlayerList") {
                Some(F::List(l)) => l.clone(),
                _ => Vec::new(),
            };
            let fresh = entries.is_empty();
            if fresh {
                entries.push(Out::new(0xbead));
            }
            let first = &mut entries[0];
            set(first, "ObjectId", F::Value(tsl_world::gff::DWORD, pc.object.id.0));
            patch_creature(first, pc, pc_state, mod_resman, rules, fresh);
            set(&mut ifo, "Mod_PlayerList", F::List(entries));
            let mut creature = pc.clone();
            if let Some(st) = pc_state {
                creature.commandable = st.commandable as u32;
            }
            state.players = vec![(community, primary, creature)];
        }
        state.ifo_raw = ifo;
    }

    /// The party's members as UpdateMembers writes them: (file, creature, state), the NPCs
    /// then the puppets, those in the world and those the party took out of it.
    fn member_files(&self) -> Vec<(String, WorldCreature, Option<State>)> {
        let p = &self.party;
        let mut out: Vec<(String, WorldCreature, Option<State>)> = Vec::new();
        let area = self.area.as_ref();
        // UpdateMembers: availnpcN for every NPC whose [n] is a creature, a member or not.
        for (npc, c, state) in p.update_members(area, &self.states) {
            out.push((format!("availnpc{npc}"), c, state));
        }
        for (&npc, &id) in &p.puppet_objects {
            if let Some(c) = area.and_then(|a| a.creature(ObjectId(id))) {
                out.push((format!("availpup{npc}"), c.data.clone(), self.states.get(&id).cloned()));
            }
        }
        for (&npc, (c, vars)) in &p.npc_saved {
            let file = format!("availnpc{npc}");
            if !out.iter().any(|o| o.0 == file) {
                out.push((file, c.clone(), vars.map(|locals| State { locals, ..State::default() })));
            }
        }
        for (&npc, (c, vars)) in &p.puppet_saved {
            let file = format!("availpup{npc}");
            if !out.iter().any(|o| o.0 == file) {
                out.push((file, c.clone(), vars.map(|locals| State { locals, ..State::default() })));
            }
        }
        out
    }

    /// GLOBALVARS.res's table: the simulation's own, as the game's save writes its live table
    /// (CSWGlobalVariableTable::Save, WriteTable); how many names it holds. The simulation's table
    /// was built and loaded by the same standalone functions (ReadCatalogue, ReadTableWithCatalogue).
    fn sync_globals(&self, table: &mut GlobalTable) -> usize {
        *table = self.globals.clone();
        table.slots().len()
    }

    /// PARTYTABLE.res with the simulation's party table and journal over the loaded one's
    /// fields (the GUI's logs and tutorial windows, the cost multipliers stay as they were).
    fn party_table_out(&self, base: &Out, played: Option<u32>) -> Out {
        let mut table = PartyTable::default();
        let bytes = tsl_world::save::party::write_party_table(base);
        if let Some(f) = tsl_world::gff::File::new(&bytes) {
            let items = match base.get("PT_COST_MULT_LIST") {
                Some(F::List(l)) => l.len(),
                _ => 0,
            };
            table.load(&f, 0, items);
        }
        let Some(t) = self.party.table.as_ref() else { return table.save() };
        let word = |v: i64| v as u32;
        // (a String of the GFF's bytes, one char each): a loaded save's own, or the name
        // CreateParty gave a new game's table (a base without one has none to carry).
        table.pc_name = t.pc_name.chars().map(|c| c as u32 as u8).collect();
        table.gold = word(t.credits);
        table.item_component = word(t.components);
        table.item_chemical = word(t.chemicals);
        for (i, v) in t.swoop_times.iter().enumerate() {
            table.swoop[i] = word(*v);
        }
        table.xp_pool = word(t.xp_pool);
        table.played_seconds = played.unwrap_or(word(t.seconds_played));
        table.controlled_npc = word(t.controlled_npc);
        table.solo_mode = t.solo_mode as u32;
        table.cheat_used = word(t.cheat_used);
        table.members = t.members.iter().map(|m| word(m.npc)).collect();
        table.leader = t.members.iter().find(|m| m.is_leader).map_or(u32::MAX, |m| word(m.npc));
        table.puppets = t.puppets.iter().map(|&p| word(p)).collect();
        for (i, a) in t.npcs.iter().take(12).enumerate() {
            table.npc_available[i] = a.available as u32;
            table.npc_selectable[i] = a.selectable as u8;
        }
        for (i, a) in t.puppets_available.iter().take(3).enumerate() {
            table.puppet_available[i] = a.available as u32;
            table.puppet_selectable[i] = a.selectable as u8;
        }
        for (i, v) in t.influence.iter().take(12).enumerate() {
            table.influence[i] = word(*v);
        }
        table.ai_state = word(t.ai_state);
        table.follow_state = word(t.follow_state);
        table.disable_regen = self.party.disable_regen;
        if let Some(map) = t.galaxy_map {
            let mask = map.planets as u32;
            for i in 0..16 {
                table.planets[i] = (mask >> i) & 1;
                table.planets_selectable[i] = (mask >> (i + 16)) & 1;
            }
            table.selected_planet = word(map.selected);
        }
        for (i, v) in t.pazaak_cards.iter().take(23).enumerate() {
            table.pazaak_cards[i] = word(*v);
        }
        for (i, v) in t.pazaak_side_deck.iter().take(10).enumerate() {
            table.side_deck[i] = word(*v);
        }
        // PT_TUT_WND_SHOWN: CSWPartyTable::SaveTableInfo writes the in-game GUI's, 0x21 bytes. The
        // viewer keeps those bits in the table's `tutorials_shown` (redemption tutorial window marks a row there when it
        // shows it); a table that never had them keeps the loaded save's.
        if !t.tutorials_shown.is_empty() {
            table.tutorial_windows = t.tutorials_shown.clone();
            table.tutorial_windows.resize(0x21, 0);
        }
        table.journal_sort = word(t.journal_sort_order);
        table.journal = t
            .journal
            .iter()
            .map(|j| JournalEntry { plot: j.plot_id.chars().map(|c| c as u32 as u8).collect(), state: word(j.state), date: word(j.date), time: word(j.time) })
            .collect();
        table.save()
    }

    /// REPUTE.fac as writes it (CResGFF "FAC ", FactionList by SaveFactions, RepList by
    /// the reputation saver: tsl-world's `factions::Manager`): the factions repute.2da makes
    /// (LoadFactions, LoadReputations) with the simulation's reputation matrix. None when repute.2da
    /// doesn't load or the matrices' sizes differ.
    fn repute_fac(&self) -> Option<Vec<u8>> {
        let bytes = self.resman.read("repute", ResType(2017)).ok().flatten()?;
        let t = tsl_world::c2da::C2da::load(&bytes).ok()?;
        let mut m = tsl_world::factions::Manager::new();
        m.load_factions(false, &t);
        m.load_reputations(&t);
        if m.count != self.factions.count || m.reputations.as_ref().map(Vec::len) != Some(self.factions.values.len()) {
            return None;
        }
        m.reputations = Some(self.factions.values.clone());
        let mut top = Out::new(u32::MAX);
        top.list("FactionList", m.save_factions()?);
        top.list("RepList", m.save_reputation_list()?);
        Some(write_gff(b"FAC ", &top))
    }

    /// The game as the simulation holds it written into `saved` (a save loaded by
    /// `GameEnv::load`: the files the simulation doesn't change stay as that save had them).
    /// `played` is the play time for PT_PLAYEDSECONDS, when the caller has one.
    pub fn save_game(&self, saved: &mut SavedGame, res: &dyn Resources, talk: &dyn Talk, played: Option<u32>) -> Result<Report, String> {
        let area = self.area.as_ref().ok_or("the simulation has no area")?;
        let module = self.module.name.to_ascii_lowercase();
        let mut report = Report { module: module.clone(), ..Report::default() };
        // The party: its creatures in the world, the player first; if started via module warp
        // without a party table, fall back to the area's PC creature so Mod_PlayerList is populated (R2-39).
        let mut party = self.party.creatures.clone();
        if party.is_empty()
            && let Some(pc_id) = area.objects.values().find_map(|t| match t {
                Thing::Creature(c) if c.data.stats.is_pc != 0 => Some(c.data.object.id.0),
                _ => None,
            })
        {
            party.push(pc_id);
        }
        let pc = party.first().and_then(|&id| area.creature(ObjectId(id))).map(|c| &c.data);
        let mut state = self.state_base(saved, &module, res, talk)?;
        let src = Source { module: &self.module, area, header: &self.area_header, states: &self.states, ids: self.ids, party: &party, now: Some((&self.clock, self.effect_counter)), tokens: &self.tokens.custom, area_map: self.area_map.as_ref(), events: &self.events };
        let _ = src.module;
        self.fill(&mut state, &src, pc);
        report.objects = [
            state.git.creatures.len(),
            state.git.items.len(),
            state.git.doors.len(),
            state.git.triggers.len(),
            state.git.encounters.len(),
            state.git.waypoints.len(),
            state.git.sounds.len(),
            state.git.placeables.len(),
            state.git.stores.len(),
            state.git.area_effects.len(),
        ];
        // The modules the party left: their states as leaving them kept them.
        let mut names: Vec<&String> = self.visited.keys().collect();
        names.sort();
        let mut others = Vec::new();
        for name in names {
            let stash = &self.visited[name];
            let Some(left) = stash.area.as_ref() else { continue };
            match self.state_base(saved, name, res, talk) {
                Ok(mut other) => {
                    let party_here: Vec<u32> = left.objects.values().filter_map(|t| if let Thing::Creature(c) = t { (c.data.stats.is_pc != 0 || c.data.party_member != 0).then_some(c.data.object.id.0) } else { None }).collect();
                    let leader = left.things().find_map(|t| if let Thing::Creature(c) = t { (c.data.stats.is_pc != 0).then_some(&c.data) } else { None });
                    let source = Source { module: &stash.module, area: left, header: &stash.area_header, states: &stash.states, ids: stash.ids, party: &party_here, now: None, tokens: &stash.tokens, area_map: stash.area_map.as_ref(), events: &stash.events };
                    self.fill(&mut other, &source, leader);
                    report.left.push(name.clone());
                    others.push(other);
                }
                Err(why) => report.skipped.push(format!("{name}: {why}")),
            }
        }
        saved.module = Some(state);
        saved.states = others;
        // Always refresh repute.fac from the simulation's live faction reputation matrix so
        // AdjustReputation / ChangeFaction changes persist across re-saves.
        match self.repute_fac() {
            Some(bytes) => {
                if let Some(existing) = saved.in_progress.iter_mut().find(|e| e.1 == restype::FAC && e.0.eq_ignore_ascii_case("repute")) {
                    existing.2 = bytes;
                } else {
                    saved.in_progress.push(("repute".to_string(), restype::FAC, bytes));
                }
                report.repute = true;
            }
            None => report.skipped.push("repute.fac: repute.2da didn't load or its matrix isn't the simulation's size".to_string()),
        }
        // The party's members and items.
        let rules: &dyn Rules = &self.rules;
        for (file, creature, st) in self.member_files() {
            let old = saved.members.iter().position(|m| m.file.eq_ignore_ascii_case(&file));
            let mut raw = match old {
                Some(i) => saved.members[i].raw.clone(),
                None => saved
                    .in_progress
                    .iter()
                    .find(|e| e.1 == restype::UTC && e.0.eq_ignore_ascii_case(&file))
                    .and_then(|e| tsl_world::save::game::raw(&e.2))
                    .unwrap_or_else(|| Out::new(u32::MAX)),
            };
            let mut creature = creature;
            if let Some(st) = &st {
                creature.commandable = st.commandable as u32;
            }
            let blank = old.is_none() && raw.fields.is_empty();
            let cur_res = LazyModuleRes::new(self, &self.module.name);
            patch_creature(&mut raw, &creature, st.as_ref(), &cur_res, rules, blank);
            match old {
                Some(i) => saved.members[i] = Member { file, creature, raw },
                None => saved.members.push(Member { file, creature, raw }),
            }
            report.members += 1;
        }
        if let Some(pc) = self.party.pc_saved.as_deref() {
            let old = saved.in_progress.iter().position(|e| e.1 == restype::UTC && e.0.eq_ignore_ascii_case("pc"));
            let bytes = self.pc_file_bytes(pc, old.map(|i| saved.in_progress[i].2.as_slice()));
            match old {
                Some(i) => saved.in_progress[i].2 = bytes,
                None => saved.in_progress.push(("pc".to_string(), restype::UTC, bytes)),
            }
            report.pc_file = true;
        }
        let raw = saved.inventory.take().map(|(_, raw)| raw).unwrap_or_else(|| Out::new(u32::MAX));
        report.items = self.party.items.len();
        saved.inventory = Some((self.party.items.clone(), raw));
        // The globals, the party table, the info.
        if let Some(table) = saved.globals.as_mut() {
            report.globals = self.sync_globals(table);
        }
        if let Some(base) = saved.party.take() {
            report.journal = self.party.table.as_ref().map_or(0, |t| t.journal.len());
            saved.party = Some(self.party_table_out(&base, played));
        }
        let last = tsl_world::save::gff::string_data(module.as_bytes());
        for (label, f) in saved.info.fields.iter_mut() {
            if label == "LASTMODULE" {
                *f = F::Data(tsl_world::gff::STRING, last.clone());
            }
        }
        Ok(report)
    }

    pub(crate) fn pc_file_bytes(&self, pc: &(WorldCreature, Option<tsl_nwscript::commands::locals::Image>), old: Option<&[u8]>) -> Vec<u8> {
        let rules: &dyn Rules = &self.rules;
        let at_the_switch = tsl_world::rules::WithPlayedNpc { inner: rules, played_npc: -1 };
        let mut raw = old.and_then(tsl_world::save::game::raw).unwrap_or_else(|| Out::new(u32::MAX));
        let blank = old.is_none() && raw.fields.is_empty();
        let st = pc.1.map(|locals| State { locals, ..State::default() });
        let cur_res = LazyModuleRes::new(self, &self.module.name);
        patch_creature(&mut raw, &pc.0, st.as_ref(), &cur_res, &at_the_switch, blank);
        tsl_world::save::game::write_pc_file(&pc.0, Some(&raw), &at_the_switch)
    }
}

/// Members the save already holds, by file (for callers that want to list what was written).
pub fn member_names(saved: &SavedGame) -> Vec<String> {
    saved.members.iter().map(|m| m.file.clone()).collect()
}

#[allow(dead_code)]
fn unused(_: &[Entry]) {}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use tsl_nwscript::commands::globals::{
        self, EXTENDED_SLOT_BASE, Found, KIND_BOOLEAN, KIND_NUMBER, Kind,
    };

    use crate::script::Runner;
    use crate::server::Server;

    fn register_all_pr_globals(runner: &mut Runner) -> Vec<String> {
        // Call every tsl-sim module's real ensure_globals() entry point!
        crate::disturbances::ensure_globals(runner);
        crate::undivided::ensure_globals(&mut runner.server);
        crate::phase_a::ensure_globals(runner);
        crate::phase_b::ensure_globals(runner);
        crate::phase_c::ensure_globals(runner);
        crate::phase_d::ensure_globals(runner);
        crate::onderon_diplomat::ensure_globals(runner);
        crate::telos_ambush::ensure_globals(runner);
        crate::polar_vision::ensure_globals(runner);
        crate::faction_bridge::ensure_globals(runner);
        crate::telos_surface_politics::ensure_globals(runner);
        crate::torment_philosophy::ensure_globals(runner);
        crate::telos_tsf_dispatch::ensure_globals(runner);
        crate::citadel_orbital::ensure_globals(runner);
        crate::citadel_hangar_shop::ensure_globals(runner);
        crate::citadel_offgrid_rooms::ensure_globals(runner);
        crate::midgame_factions::ensure_globals(runner);
        crate::resonance_cascades::ensure_globals(runner);
        crate::telos_palindrome::ensure_globals(runner);

        // Also explicitly register single-key sim + render space_quests PR_* globals.
        let extra_pr_numbers = [
            crate::load::GLOBAL_TELOS_ARRIVED,
            crate::ithorian_attack::GLOBAL_ITH_CORPSES,
            "PR_SPC_UMBILICAL",
            "PR_SPC_END_0",
            "PR_SPC_END_1",
            "PR_SPC_END_2",
            "PR_SPC_END_3",
            "PR_SPC_END_4",
            "PR_SPC_END_5",
            "PR_SPC_END_6",
            "PR_SPC_END_7",
            "PR_SPC_END_8",
            "PR_REP_MID_EX",
        ];
        for key in extra_pr_numbers {
            let slot = globals::add(&mut runner.server.globals, key.as_bytes(), KIND_NUMBER);
            assert!(slot.is_some(), "PR_* global {key} MUST NOT drop");
        }

        // Collect every registered extended PR_* number key across all modules!
        runner
            .server
            .globals
            .extended
            .iter()
            .filter(|e| e.kind == KIND_NUMBER)
            .map(|e| String::from_utf8(e.name.clone()).expect("ASCII PR_* key"))
            .collect()
    }

    fn verify_tslrcm_and_full_capacity_scenario(vanilla_numbers: usize, vanilla_booleans: usize) {
        let mut server = Server::blank_for_test();
        for i in 0..vanilla_numbers {
            let key = format!("TSLRCM_NUM_{i:04}");
            assert!(
                globals::add(&mut server.globals, key.as_bytes(), KIND_NUMBER).is_some(),
                "vanilla slot {i} must fit"
            );
            assert!(matches!(
                globals::set_value_number(&mut server.globals, key.as_bytes(), ((i * 13 + 5) % 251) as u8),
                Found::Index(_)
            ));
        }
        for i in 0..vanilla_booleans {
            let key = format!("TSLRCM_BL_{i:03}");
            assert!(
                globals::add(&mut server.globals, key.as_bytes(), KIND_BOOLEAN).is_some(),
                "vanilla bool {i} must fit"
            );
            assert!(matches!(
                globals::set_value_boolean(&mut server.globals, key.as_bytes(), (i % 2) as i32),
                Found::Index(_)
            ));
        }

        let mut runner = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        let pr_keys = register_all_pr_globals(&mut runner);
        assert!(
            pr_keys.len() >= 140,
            "expected >= 140 distinct PR_* globals registered across all sim modules, got {}",
            pr_keys.len()
        );

        // Also register extended PR_* booleans alongside PR_* numbers.
        let pr_bool_keys = ["PR_TEST_BOOL_A", "PR_TEST_BOOL_B", "PR_TEST_BOOL_C"];
        for (idx, key) in pr_bool_keys.iter().enumerate() {
            let slot = globals::add(&mut runner.server.globals, key.as_bytes(), KIND_BOOLEAN)
                .expect("PR_* bool must never drop");
            assert!(slot >= EXTENDED_SLOT_BASE);
            assert!(matches!(
                globals::set_value_boolean(&mut runner.server.globals, key.as_bytes(), (idx % 2) as i32),
                Found::Index(_)
            ));
        }

        // Verify ZERO vanilla slot consumption, ZERO drops, ZERO slot collisions!
        assert_eq!(
            runner.server.globals.counts(),
            [vanilla_booleans as i32, vanilla_numbers as i32, 0, 0],
            "PR_* globals MUST NOT consume any vanilla GLOBALVARS.res slots"
        );
        let mut seen_slots = HashSet::new();
        let mut expected_vals: Vec<(String, u8)> = Vec::with_capacity(pr_keys.len());
        for (idx, key) in pr_keys.iter().enumerate() {
            let slot = globals::find(&runner.server.globals, key.as_bytes())
                .unwrap_or_else(|| panic!("PR_* global {key} missing after registration"));
            assert!(slot >= EXTENDED_SLOT_BASE, "{key} must reside in extended store");
            assert!(seen_slots.insert(slot), "{key} collided on slot {slot}");
            // Exercise full signed i8 range (-100..=+100) and unsigned bitmasks (1..=254)!
            let raw = if idx % 3 == 0 {
                ((-100i16 + ((idx * 7) % 201) as i16) as i8) as u8
            } else {
                ((idx * 17 + 11) % 253 + 1) as u8
            };
            assert!(
                matches!(globals::set_value_number(&mut runner.server.globals, key.as_bytes(), raw), Found::Index(_)),
                "write to {key} must succeed"
            );
            expected_vals.push((key.clone(), raw));
        }

        // Run Server::sync_globals + GLOBALVARS.res save-to-bytes -> load-from-bytes round-trip!
        let mut saved_table = tsl_world::save::globals::new_table();
        let total_slots = runner.server.sync_globals(&mut saved_table);
        assert_eq!(total_slots, vanilla_numbers + vanilla_booleans + pr_keys.len() + pr_bool_keys.len());
        let gvt_bytes = tsl_world::save::globals::write_table(&saved_table);

        // Vanilla retail GFF reader (`tsl-formats`) MUST parse GLOBALVARS.res cleanly with 100%
        // intact vanilla values and zero buffer overflow past 1,000 numbers!
        let parsed_vanilla = tsl_formats::save::globals::Globals::parse(&gvt_bytes)
            .expect("GLOBALVARS.res must stay 100% compatible with retail GFF parsers");
        assert_eq!(parsed_vanilla.numbers.len(), vanilla_numbers);
        assert_eq!(parsed_vanilla.booleans.len(), vanilla_booleans);

        // Reload into a fresh table pre-populated with the exact retail catalogue (mirroring SavedGame::load).
        let mut reloaded = tsl_world::save::globals::new_table();
        for i in 0..vanilla_numbers {
            globals::add(&mut reloaded, format!("TSLRCM_NUM_{i:04}").as_bytes(), KIND_NUMBER).unwrap();
        }
        for i in 0..vanilla_booleans {
            globals::add(&mut reloaded, format!("TSLRCM_BL_{i:03}").as_bytes(), KIND_BOOLEAN).unwrap();
        }
        let report = tsl_world::save::globals::load(&mut reloaded, &gvt_bytes)
            .expect("reloaded GLOBALVARS.res must be valid GFF");
        assert!(report.clean(), "GLOBALVARS.res reload report must be clean: {report:?}");
        assert_eq!(reloaded.outside, 0);
        assert_eq!(reloaded.counts(), [vanilla_booleans as i32, vanilla_numbers as i32, 0, 0]);

        // Assert 100% bit-exact persistence of EVERY vanilla and EVERY PR_* global!
        for i in 0..vanilla_numbers {
            let key = format!("TSLRCM_NUM_{i:04}");
            assert_eq!(
                globals::get_value_number(&reloaded, key.as_bytes()).1,
                ((i * 13 + 5) % 251) as u8,
                "vanilla {key} corrupted"
            );
        }
        for i in 0..vanilla_booleans {
            let key = format!("TSLRCM_BL_{i:03}");
            assert_eq!(
                globals::get_value_boolean(&reloaded, key.as_bytes()).1,
                (i % 2) as i32,
                "vanilla bool {key} corrupted"
            );
        }
        for (key, expected_raw) in &expected_vals {
            let (found, got_raw) = globals::get_value_number(&reloaded, key.as_bytes());
            assert!(matches!(found, Found::Index(_)), "reloaded {key} missing");
            assert_eq!(got_raw, *expected_raw, "PR_* {key} value mismatch after round-trip");
            assert_eq!(
                globals::value(&reloaded, key.as_bytes(), Kind::Number),
                i32::from(*expected_raw as i8),
                "PR_* {key} GetGlobalNumber sign-extension mismatch"
            );
        }
        for (idx, key) in pr_bool_keys.iter().enumerate() {
            assert_eq!(
                globals::get_value_boolean(&reloaded, key.as_bytes()).1,
                (idx % 2) as i32,
                "PR_* bool {key} mismatch"
            );
        }
    }

    #[test]
    fn tslrcm_897_and_full_1000_vanilla_slots_persist_every_pr_global_with_zero_drops() {
        // 1. Live TSLRCM baseline: 897 retail KIND_NUMBER + 650 retail KIND_BOOLEAN rows.
        verify_tslrcm_and_full_capacity_scenario(897, 650);
        // 2. Absolute worst-case saturation: 1,000/1,000 KIND_NUMBER + 900/900 KIND_BOOLEAN rows.
        verify_tslrcm_and_full_capacity_scenario(1000, 900);
    }

    #[test]
    fn live_retail_globalcat_2da_plus_all_pr_globals_roundtrips_cleanly() {
        let game = [
            std::env::var_os("REDEMPTION_GAME_DIR").map(std::path::PathBuf::from),
            std::env::var_os("TSL_GAME_DIR").map(std::path::PathBuf::from),
            Some(std::path::PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(std::path::PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists());
        let Some(game) = game else { return };

        let resman = crate::server::module_resources(&game, "201tel").expect("open ResMan");
        let raw_2da = resman
            .read("globalcat", tsl_formats::ResType(2017))
            .expect("read globalcat.2da")
            .expect("globalcat.2da exists");
        let mut server = Server::blank_for_test();
        server.globals =
            tsl_world::save::globals::from_globalcat(&raw_2da).expect("parse live globalcat.2da");
        let retail_counts = server.globals.counts();
        assert!(retail_counts[1] >= 800, "live retail globalcat.2da must load >= 800 numbers, got {retail_counts:?}");

        let mut runner = Runner::new(server, tsl_nwscript::nss::Definitions::parse("").unwrap());
        let pr_keys = register_all_pr_globals(&mut runner);
        assert_eq!(
            runner.server.globals.counts(),
            retail_counts,
            "registering all {} PR_* globals must leave live globalcat counts untouched",
            pr_keys.len()
        );
        for (i, key) in pr_keys.iter().enumerate() {
            let val = ((i * 29 + 7) % 250 + 1) as u8;
            assert!(matches!(
                globals::set_value_number(&mut runner.server.globals, key.as_bytes(), val),
                Found::Index(_)
            ));
        }

        let bytes = tsl_world::save::globals::write_table(&runner.server.globals);
        let mut reloaded =
            tsl_world::save::globals::from_globalcat(&raw_2da).expect("fresh live globalcat.2da");
        let report = tsl_world::save::globals::load(&mut reloaded, &bytes).expect("valid GVT");
        assert!(report.clean(), "live globalcat reload report must be clean: {report:?}");
        assert_eq!(reloaded.counts(), retail_counts);
        for (i, key) in pr_keys.iter().enumerate() {
            let expected = ((i * 29 + 7) % 250 + 1) as u8;
            assert_eq!(globals::get_value_number(&reloaded, key.as_bytes()).1, expected);
        }
    }
}
