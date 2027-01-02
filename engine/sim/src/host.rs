//! The engine functions scripts call, answered over the server's state (CSWVirtualMachine-
//! Commands' handlers). The pure ones are tsl-nwscript's `builtins`; the rules shared with
//! legacy-hook (globals, locals, rand, the tag table, the nearest-object search, facing and
//! distance) are tsl-nwscript's `commands`, here over tsl-sim's world; the rest follow the
//! handlers as legacy-hook's world.rs documents them. Anything else answers "not modelled".
//!
//! Action* functions add to the object's action queue (`actions`: the nodes the game's
//! handlers add); GetCurrentAction reads the queue, ClearAllActions empties it.

use std::rc::Rc;

use tsl_nwscript::Type;
use tsl_nwscript::builtins::{self, args_from_slots};
use tsl_nwscript::commands::{self, INVALID, globals, inventory, kind, locals, nearest, random, tags};
use tsl_nwscript::ncs::Ncs;
use tsl_nwscript::vm::{self, Value, Vm, VmError};
use tsl_world::{Item, ObjectId};

use crate::area::Thing;
use crate::events::{self, Data, ScriptEvent, script_event};
use crate::script::{Answer, ENGINE_EVENT, ENGINE_LOCATION, Engine, NOT_MODELLED, Observer, RunInfo, Runner, situation};
use crate::server::Server;

/// The VM's host while a script runs: the runner, who's watching, the script and its
/// OBJECT_SELF.
pub struct Host<'a> {
    pub runner: &'a mut Runner,
    pub observer: &'a mut dyn Observer,
    pub script: String,
    pub self_object: u32,
    pub ncs: Rc<Ncs>,
}

/// The type byte of an object of the area.
pub fn thing_kind(thing: &Thing) -> u8 {
    match thing {
        Thing::Creature(_) => kind::CREATURE,
        Thing::Item(_) => kind::ITEM,
        Thing::Door(_) => kind::DOOR,
        Thing::Trigger(_) => kind::TRIGGER,
        Thing::Encounter(_) => kind::ENCOUNTER,
        Thing::Waypoint(_) => kind::WAYPOINT,
        Thing::Sound(_) => kind::SOUND,
        Thing::Placeable(_) => kind::PLACEABLE,
        Thing::Store(_) => kind::STORE,
        Thing::AreaOfEffect(_) => kind::AREA_OF_EFFECT,
    }
}

/// An item anywhere: in an inventory or equipment of the area's objects, in a container, or
/// the party's.
pub fn find_item(s: &Server, id: u32) -> Option<&Item> {
    fn within(items: &[Item], id: u32) -> Option<&Item> {
        for item in items {
            if item.object.id.0 == id {
                return Some(item);
            }
            if let Some(found) = within(&item.contents, id) {
                return Some(found);
            }
        }
        None
    }
    if let Some(found) = within(&s.party.items, id) {
        return Some(found);
    }
    let area = s.area.as_ref()?;
    for thing in area.objects.values() {
        let found = match thing {
            Thing::Creature(c) => within(&c.data.inventory, id).or_else(|| c.data.equipment.iter().find_map(|(_, i)| within(std::slice::from_ref(i), id))),
            Thing::Placeable(p) => within(&p.inventory, id),
            Thing::Store(st) => within(&st.inventory, id),
            Thing::Item(i) => within(std::slice::from_ref(i), id),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn int(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn float(args: &[Value], i: usize) -> Option<f32> {
    match args.get(i)? {
        Value::Float(v) => Some(*v),
        _ => None,
    }
}

fn string(args: &[Value], i: usize) -> Option<&str> {
    match args.get(i)? {
        Value::String(v) => Some(v),
        _ => None,
    }
}

fn object(args: &[Value], i: usize) -> Option<u32> {
    match args.get(i)? {
        Value::Object(v) => Some(*v),
        _ => None,
    }
}

fn engine(args: &[Value], i: usize, kind: u8) -> Option<u32> {
    match args.get(i)? {
        Value::Engine(k, h) if *k == kind => Some(*h),
        _ => None,
    }
}

fn bytes(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

fn text(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

fn push(values: Vec<Value>) -> Answer {
    Answer::Push(values)
}

fn obj(id: u32) -> Answer {
    Answer::Push(vec![Value::Object(id)])
}

fn int_answer(v: i32) -> Answer {
    Answer::Push(vec![Value::Int(v)])
}

fn void() -> Answer {
    Answer::Push(Vec::new())
}

/// TSL_CALL_TRACE: the object whose scripts' engine calls are printed (`all`, or a hex id like 0xc2b).
fn call_trace_wants(object: u32) -> bool {
    static FILTER: std::sync::OnceLock<Option<Option<u32>>> = std::sync::OnceLock::new();
    let filter = FILTER.get_or_init(|| {
        let v = std::env::var("TSL_CALL_TRACE").ok()?;
        if v.eq_ignore_ascii_case("all") { Some(None) } else { Some(Some(u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()?)) }
    });
    match filter {
        None => false,
        Some(None) => true,
        Some(Some(id)) => *id == object,
    }
}

/// The arguments the VM didn't model (an unexpected type): left as not modelled.
const BAD_ARGS: Answer = Answer::NotModelled("arguments of unexpected types");

impl vm::Host for Host<'_> {
    fn call(&mut self, vm: &mut Vm<'_>, routine: u16, argc: u8) -> Result<(), VmError> {
        let Some(function) = self.runner.scripts.defs.functions.get(routine as usize).cloned() else {
            return Err(VmError::Engine(-0x6c));
        };
        let params = &function.params[..(argc as usize).min(function.params.len())];
        let slots: usize = params.iter().map(|p| p.ty.slots()).sum();
        let mut popped = Vec::with_capacity(slots);
        for _ in 0..slots {
            popped.push(vm.pop()?);
        }
        popped.reverse();
        let args = args_from_slots(params, &popped).ok_or(VmError::BadStack)?;
        let wants_action = params.iter().any(|p| p.ty == Type::Action);
        self.runner.stats.calls += 1;
        let picks_talent = matches!(function.name.as_str(), "GetCreatureTalentBest" | "GetCreatureTalentRandom");
        if picks_talent {
            self.runner.talent_hint = self.observer.recorded_talent(routine);
        }
        let ours = self.answer(&function.name, &args, vm, wants_action);
        if picks_talent {
            self.runner.talent_hint = None;
        }
        if let Answer::NotModelled(why) = ours {
            *self.runner.stats.not_modelled.entry(function.name.clone()).or_default() += 1;
            let reasons = self.runner.stats.not_modelled_why.entry(function.name.clone()).or_default();
            if reasons.len() < 4 && !reasons.contains(&why) {
                reasons.push(why);
            }
        }
        let answer = self.observer.call(routine, &function.name, &args, ours);
        // TSL_CALL_TRACE=ID (hex, 0x..) or all: every engine call a script makes for that OBJECT_SELF with its
        // arguments and the answer, on stderr (to read what k_ai_master asks a companion and is told).
        if call_trace_wants(self.self_object) {
            eprintln!("call {:#x} {} {}({args:?}) -> {answer:?} at {:?}", self.self_object, self.script, function.name, self.runner.now());
        }
        match answer {
            Answer::Push(values) => {
                for v in values {
                    vm.push(v);
                }
                Ok(())
            }
            Answer::NotModelled(_) => Err(VmError::Engine(NOT_MODELLED)),
            Answer::Fail(code) => Err(VmError::Engine(code)),
        }
    }

    fn engine_equal(&mut self, kind: u8, a: u32, b: u32) -> bool {
        // GetEqualGameDefinedStructure: tsl-nwscript's vm_structs.
        use tsl_nwscript::commands::vm_structs::{EventLists, Structure, TalentFields, equal};
        fn view(e: &Engine) -> Structure<'_> {
            match e {
                Engine::Effect(effect) => Structure::Effect(effect.id),
                Engine::Event(ev) => Structure::Event(EventLists { integers: &ev.integers, floats: &ev.floats, objects: &ev.objects, strings: &ev.strings }),
                Engine::Location { position, orientation } => Structure::Location { position: *position, orientation: *orientation },
                &Engine::Talent { kind, id, item, property, class, caster_level, meta } => Structure::Talent(TalentFields { kind, id, class, item, property, caster_level, meta }),
            }
        }
        match (self.runner.engine_value(a), self.runner.engine_value(b)) {
            (Some(x), Some(y)) => equal(i32::from(kind), &view(x), &view(y)) != 0,
            // A handle the simulation didn't make (a replay's): the same handle only.
            _ => a == b,
        }
    }
}

impl Runner {
    /// An engine function called by name as a script's ACTION would, for `self_object`: its
    /// answer (the values it pushes, a failure or "not modelled"). For tests and tools that
    /// have no script to run; the call is counted and nothing is observed.
    pub fn engine_call(&mut self, name: &str, args: &[Value], self_object: u32) -> Answer {
        // A script that only returns: the call's VM.
        let mut file = b"NCS V1.0B".to_vec();
        file.extend(((tsl_nwscript::ncs::CODE_START + 2) as u32).to_be_bytes());
        file.extend([0x20, 0x00]);
        let ncs = Rc::new(Ncs::decode(&file).expect("a script that returns"));
        let mut vm = Vm::new(&ncs).with_self(self_object);
        let mut observer = crate::script::Quiet;
        self.stats.calls += 1;
        let mut host = Host { runner: self, observer: &mut observer, script: String::new(), self_object, ncs: ncs.clone() };
        let wants_action = false;
        host.answer(name, args, &mut vm, wants_action)
    }
}

impl Host<'_> {
    fn server(&mut self) -> &mut Server {
        &mut self.runner.server
    }

    fn kind_of(&self, id: u32) -> Option<u8> {
        self.runner.object_kind(id)
    }

    /// An object above an area (it has a position).
    fn placed(&self, id: u32) -> Option<&Thing> {
        self.runner.object_kind(id)?;
        self.runner.server.area.as_ref()?.get(ObjectId(id))
    }

    fn position(&self, id: u32) -> Option<[f32; 3]> {
        self.placed(id).map(|t| t.object().position())
    }

    fn creature(&self, id: u32) -> Option<&tsl_world::Creature> {
        match self.placed(id)? {
            Thing::Creature(c) => Some(&c.data),
            _ => None,
        }
    }

    fn tag_of(&self, id: u32) -> Option<Vec<u8>> {
        let s = &self.runner.server;
        match self.kind_of(id)? {
            kind::MODULE => Some(s.module.tag.clone()),
            kind::AREA => Some(s.area_header.tag.clone()),
            kind::ITEM => find_item(s, id).map(|i| i.object.tag.clone()),
            _ => self.placed(id).map(|t| t.object().tag.clone()),
        }
    }

    fn party_member(&self, id: u32) -> bool {
        self.runner.server.party.creatures.contains(&id) || self.creature(id).is_some_and(|c| c.party_member != 0)
    }

    /// The client's party, member `index` (GetPartyMemberByIndex: CSWParty::GetCharacter's
    /// slot, for a creature that exists): only once it's set up.
    fn party_index(&self, index: i32) -> u32 {
        let p = &self.runner.server.party;
        if !p.client_ready {
            return INVALID;
        }
        usize::try_from(index).ok().and_then(|i| p.client_slots.get(i)).copied().filter(|&id| self.runner.object_kind(id).is_some()).unwrap_or(INVALID)
    }

    fn unstealth_party(&mut self) {
        let ids: Vec<u32> = self.runner.server.party.creatures.clone();
        for id in ids {
            if self.creature(id).is_none() {
                continue;
            }
            let activity = crate::combat::field(self.runner, id, tsl_combat::cast::field::ACTIVITY_1120);
            if activity & 1 == 0 && self.runner.server.state(id).is_none_or(|s| s.perception.stealth_mode == 0) {
                continue;
            }
            self.runner.set_activity(id, 1, false, 1);
        }
    }

    fn locals_of(&mut self, id: u32) -> Option<&mut locals::Image> {
        self.kind_of(id)?;
        Some(&mut self.server().state_mut(id).locals)
    }

    /// One engine function's answer (and its effects on the server).
    fn answer(&mut self, name: &str, a: &[Value], vm: &mut Vm<'_>, wants_action: bool) -> Answer {
        if let Some(f) = builtins::find(name) {
            return match f(a) {
                Some(values) => push(values),
                None => Answer::NotModelled("a pure function's edge case"),
            };
        }
        if wants_action {
            return self.stored_action_call(name, a, vm);
        }
        // Gold, stacks, the return button, location globals (script_state.rs); before dialogue for
        // the parameters a replay doesn't know.
        if let Some(answer) = crate::script_state::answer(self, name, a) {
            return answer;
        }
        if let Some(answer) = crate::pazaak::answer(self.runner, name, a) {
            return answer;
        }
        if let Some(answer) = crate::dialogue::answer(self, name, a) {
            return answer;
        }
        // The combat fields the round keeps (combat.rs); GetIsInCombat with its integer.
        if name == "GetIsInCombat"
            && let Some(v) = crate::combat::get_is_in_combat(self.runner, a)
        {
            return push(vec![v]);
        }
        let objects: Vec<u32> = a.iter().filter_map(|v| if let Value::Object(o) = v { Some(*o) } else { None }).collect();
        if let Some(v) = crate::combat::answer_for(self.runner, name, &objects, self.self_object) {
            return push(vec![v]);
        }
        // The creature handlers over tsl-rules (creature_stats.rs) and perception's.
        if let Some(answer) = crate::creature_stats::answer(self.runner, self.self_object, name, a) {
            return answer;
        }
        if let Some(answer) = crate::perception::answer(self.runner, name, self.self_object, a) {
            return answer;
        }
        // CreateObject (create.rs).
        if let Some(answer) = crate::create::answer(self.runner, name, self.self_object, a) {
            return answer;
        }
        // Items arriving in inventories (items.rs: CreateItemOnObject).
        if let Some(answer) = crate::items::answer(self.runner, name, self.self_object, a) {
            return answer;
        }
        // The spell scripts' routines (cast.rs).
        if let Some(answer) = crate::cast::answer(self.runner, self.self_object, name, a) {
            return answer;
        }
        // GetFirstInPersistentObject / GetNextInPersistentObject (aoe.rs).
        if let Some(answer) = self.runner.aoe_answer(name, a) {
            return answer;
        }
        // The creature AI's script routines (script_ai.rs).
        if let Some(answer) = crate::script_ai::answer(self.runner, self.observer, self.self_object, name, a) {
            return answer;
        }
        // The world journal, the party's and the factions' routines, the text routines the lifts of
        // srv-cre-script-routines-party-journal-items hold (script_journal_party.rs).
        if let Some(answer) = crate::script_journal_party::answer(self.runner, self.observer, self.self_object, name, a) {
            return answer;
        }
        // The party's experience, available NPCs, puppets, solo mode and influence (party_world.rs).
        if let Some(answer) = crate::party_world::answer(self, name, a, vm) {
            return answer;
        }
        // The quest journal (journal.rs); the experience a quest step gave goes to the party.
        if let Some(answer) = crate::journal::answer(self.runner, name, a) {
            crate::party_world::give_pending_quest_xp(self, vm);
            return answer;
        }
        // The one-liners and barks (barks.rs): SpeakOneLinerConversation, BarkString.
        if let Some(answer) = crate::barks::answer(self.runner, self.observer, self.self_object, name, a) {
            return answer;
        }
        // Fields of one object and the area's questions (script_misc.rs).
        if let Some(answer) = crate::script_misc::answer(self.runner, self.observer, self.self_object, name, a) {
            return answer;
        }
        // The creature, combat and action routines tsl-nwscript's script_routines holds (script_routines.rs).
        if let Some(answer) = crate::script_routines::answer(self.runner, self.observer, self.self_object, name, a) {
            return answer;
        }
        // The routines that reach the client (sound, music, movies, screens, the module change), run by
        // tsl-nwscript's presentation lift (presentation.rs).
        if let Some(answer) = crate::presentation::answer(self.runner, self.observer, self.self_object, name, a) {
            return answer;
        }
        match self.world(name, a, vm) {
            Some(answer) => answer,
            None => BAD_ARGS,
        }
    }

    /// DelayCommand, AssignCommand, ActionDoCommand: the stored action the last STORESTATE
    /// left.
    fn stored_action_call(&mut self, name: &str, a: &[Value], vm: &mut Vm<'_>) -> Answer {
        let Some(action) = vm.stored_action() else { return Answer::Fail(-0x6c) };
        let me = self.self_object;
        let me_exists = self.kind_of(me).is_some();
        match name {
            // DelayCommand(seconds, action): for a calling object that exists, an
            // event of type 1 for it from itself, _ftol(seconds * 1000) ms from now (refused for
            // a day or more, or a negative time).
            "DelayCommand" => {
                let Some(seconds) = float(a, 0) else { return BAD_ARGS };
                if me_exists {
                    let ms = ftol(seconds as f64 * 1000.0) as u32;
                    let data = Data::Situation(Box::new(situation(&self.script, action)));
                    let s = self.server();
                    s.events.add_delta(&s.clock, 0, ms, me, me, events::kind::TIMED_EVENT, data);
                }
                void()
            }
            // AssignCommand(object, action): for an object that exists, an event of
            // type 1 for it from the caller, due now.
            "AssignCommand" => {
                let Some(target) = object(a, 0) else { return BAD_ARGS };
                if self.kind_of(target).is_some() {
                    let from = if me_exists { me } else { INVALID };
                    let data = Data::Situation(Box::new(situation(&self.script, action)));
                    let s = self.server();
                    s.events.add_delta(&s.clock, 0, 0, from, target, events::kind::TIMED_EVENT, data);
                }
                void()
            }
            // ActionDoCommand(action): action 0x25 with the situation on a caller
            // that takes commands.
            "ActionDoCommand" => {
                let situation = situation(&self.script, action);
                self.action_routine(name, a, Some(situation))
            }
            _ => Answer::NotModelled("an engine function taking an action"),
        }
    }

    /// An Action* routine (`actions`): void, the call counted when the simulation doesn't plan
    /// what it adds.
    fn action_routine(&mut self, name: &str, a: &[Value], situation: Option<crate::events::Situation>) -> Answer {
        let me = self.self_object;
        if let crate::actions::Called::NotModelled(_) = self.runner.action_call(me, name, a, situation) {
            *self.runner.stats.unplanned_actions.entry(name.to_string()).or_default() += 1;
        }
        void()
    }

    /// The engine functions over the world. None: arguments of the wrong types.
    fn world(&mut self, name: &str, a: &[Value], vm: &mut Vm<'_>) -> Option<Answer> {
        let me = self.self_object;
        Some(match name {
            // --- objects ---------------------------------------------------------------
            "GetIsObjectValid" => int_answer(self.kind_of(object(a, 0)?).is_some() as i32),
            "GetObjectType" => int_answer(commands::script_object_type(self.kind_of(object(a, 0)?).unwrap_or(0))),
            // An untagged object gives "" (the game's null string looks the same in a log).
            "GetTag" => match self.tag_of(object(a, 0)?) {
                Some(tag) => push(vec![Value::String(text(&tag))]),
                None => push(vec![Value::String(String::new())]),
            },
            // and CSWSModule::GetWaypoint: tsl-module's lifts (module_tags.rs).
            "GetObjectByTag" => {
                let tag = tags::tag_arg(string(a, 0)?);
                // While player_override is set (pre-join Mod_OnModLoad / GIT OnEnters), vanilla
                // KOTOR II has not run CreateParty yet. Hide carried party creatures so scripts
                // like 151har's a_kreiafordlg151 wait until Mod_OnClientEntr (with the live PC).
                let hidden: &[u32] = if self.runner.server.player_override.is_some() {
                    &self.runner.server.party.creatures
                } else {
                    &[]
                };
                match crate::module_tags::object_by_tag_excluding(&self.runner.server.module.tags, &tag, int(a, 1)?, hidden) {
                    Ok(id) => obj(id),
                    Err(_) => Answer::NotModelled("GetObjectByTag before the table"),
                }
            }
            "GetWaypointByTag" => {
                let tag = tags::tag_arg(string(a, 0)?);
                let runner = &*self.runner;
                let type_of = |id: u32| runner.object_kind(id);
                match crate::module_tags::waypoint_by_tag(&runner.server.module.tags, &tag, &type_of) {
                    Ok(id) => obj(id),
                    Err(_) => Answer::NotModelled("the tag table"),
                }
            }
            "GetModule" => obj(self.runner.server.module.id),
            "GetArea" => {
                let id = object(a, 0)?;
                obj(match self.kind_of(id) {
                    Some(kind::AREA) => id,
                    Some(k) if k > kind::AREA => self.placed(id).map_or(INVALID, |t| t.object().area.0),
                    _ => INVALID,
                })
            }
            "GetPosition" => {
                let at = self.position(object(a, 0)?).unwrap_or([0.0; 3]);
                push(at.map(Value::Float).to_vec())
            }
            "GetFacing" => match self.placed(object(a, 0)?) {
                Some(t) => match commands::facing(t.object().orientation()) {
                    Some(f) => push(vec![Value::Float(f)]),
                    None => Answer::NotModelled("a NaN orientation"),
                },
                None => push(vec![Value::Float(-1.0)]),
            },
            "GetLocation" => {
                let (position, orientation) = self.placed(object(a, 0)?).map_or(([0.0; 3], [0.0; 3]), |t| (t.object().position(), t.object().orientation()));
                let h = self.runner.new_engine(Engine::Location { position, orientation });
                push(vec![Value::Engine(ENGINE_LOCATION, h)])
            }
            "Location" => {
                let position = [float(a, 0)?, float(a, 1)?, float(a, 2)?];
                let facing = float(a, 3)?;
                if !facing.is_finite() {
                    return Some(Answer::NotModelled("a NaN facing"));
                }
                let r = facing as f64 * builtins::DEGREES_TO_RADIANS;
                let orientation = builtins::normalize([r.cos() as f32, r.sin() as f32, 0.0]);
                let h = self.runner.new_engine(Engine::Location { position, orientation });
                push(vec![Value::Engine(ENGINE_LOCATION, h)])
            }
            "GetPositionFromLocation" => match self.runner.engine_value(engine(a, 0, ENGINE_LOCATION)?) {
                Some(Engine::Location { position, .. }) => push(position.map(Value::Float).to_vec()),
                _ => push(vec![Value::Float(0.0); 3]),
            },
            "GetDistanceBetween" => {
                let (x, y) = (object(a, 0)?, object(a, 1)?);
                let d = match (self.kind_of(x), self.kind_of(y)) {
                    (Some(_), Some(_)) => match (self.position(x), self.position(y)) {
                        (Some(p), Some(q)) => commands::distance(p, q),
                        _ => return Some(Answer::NotModelled("a distance to an object without a position")),
                    },
                    _ => 0.0,
                };
                push(vec![Value::Float(d)])
            }
            "GetDistanceToObject" | "GetDistanceToObject2D" => {
                let target = object(a, 0)?;
                let (Some(mine), Some(theirs)) = (self.placed(me), self.placed(target)) else { return Some(push(vec![Value::Float(-1.0)])) };
                if mine.object().area != theirs.object().area {
                    return Some(push(vec![Value::Float(-1.0)]));
                }
                let (p, q) = (theirs.object().position(), mine.object().position());
                let d = if name == "GetDistanceToObject" {
                    commands::distance(p, q)
                } else {
                    let d = [commands::sub(p[0], q[0]), commands::sub(p[1], q[1]), 0.0];
                    (commands::dot_self(d) as f64).sqrt() as f32
                };
                push(vec![Value::Float(d)])
            }
            "GetNearestObjectByTag" => {
                let tag = tags::tag_arg(string(a, 0)?);
                self.nearest(object(a, 1)?, int(a, 2)?, &|_, t| Some(t.object().tag == tag))
            }
            "GetNearestObject" => {
                let mask = int(a, 0)?;
                self.nearest(object(a, 1)?, int(a, 2)?, &|_, t| Some(commands::kind_in_mask(mask, thing_kind(t))))
            }
            "GetNearestCreature" => {
                let criteria = [(int(a, 0)?, int(a, 1)?), (int(a, 4)?, int(a, 5)?), (int(a, 6)?, int(a, 7)?)];
                let target = object(a, 2)?;
                let nth = int(a, 3)?;
                self.nearest_creature(target, nth, criteria)
            }
            "GetFirstObjectInArea" | "GetNextObjectInArea" => self.object_in_area(object(a, 0)?, int(a, 1)?, name == "GetFirstObjectInArea"),
            "GetFirstObjectInShape" | "GetNextObjectInShape" => self.object_in_shape(a, name == "GetFirstObjectInShape"),
            // --- variables -------------------------------------------------------------
            "GetLocalBoolean" | "GetLocalNumber" => {
                let k = if name == "GetLocalBoolean" { globals::Kind::Boolean } else { globals::Kind::Number };
                let (id, index) = (object(a, 0)?, int(a, 1)?);
                int_answer(self.locals_of(id).map_or(0, |l| locals::value(l, index, k)))
            }
            "SetLocalBoolean" | "SetLocalNumber" => {
                let k = if name == "SetLocalBoolean" { globals::Kind::Boolean } else { globals::Kind::Number };
                let (id, index, value) = (object(a, 0)?, int(a, 1)?, int(a, 2)?);
                if let Some(l) = self.locals_of(id) {
                    locals::set(l, index, value, k);
                }
                void()
            }
            "GetGlobalBoolean" | "GetGlobalNumber" => {
                let k = if name == "GetGlobalBoolean" { globals::Kind::Boolean } else { globals::Kind::Number };
                match globals::name_arg(string(a, 0)?) {
                    Some(n) => int_answer(self.runner.server.globals.get(&n, k)),
                    None => int_answer(0),
                }
            }
            "SetGlobalBoolean" | "SetGlobalNumber" | "IncrementGlobalNumber" | "DecrementGlobalNumber" => {
                let value = int(a, 1)?;
                if let Some(n) = globals::name_arg(string(a, 0)?) {
                    let g = &mut self.server().globals;
                    let current = g.get(&n, globals::Kind::Number);
                    let (k, new) = match name {
                        "SetGlobalBoolean" => (globals::Kind::Boolean, value),
                        "SetGlobalNumber" => (globals::Kind::Number, value),
                        "IncrementGlobalNumber" => (globals::Kind::Number, current.wrapping_add(value)),
                        _ => (globals::Kind::Number, current.wrapping_sub(value)),
                    };
                    g.set(&n, k, new);
                }
                void()
            }
            "GetGlobalString" => match globals::name_arg(string(a, 0)?) {
                Some(n) => push(vec![Value::String(self.runner.server.globals.string(&n).map(text).unwrap_or_default())]),
                None => push(vec![Value::String(String::new())]),
            },
            "SetGlobalString" => {
                if let Some(n) = globals::name_arg(string(a, 0)?) {
                    let v = bytes(string(a, 1)?);
                    self.server().globals.set_string(&n, &v);
                }
                void()
            }
            "GetRunScriptVar" => int_answer(self.runner.server.run_script_var),
            // The VM's parameters are what the last dialogue node's script set: dialogue isn't
            // modelled.
            "GetScriptParameter" | "GetScriptStringParameter" => Answer::NotModelled("dialogue's script parameters"),
            "GetFirstItemInInventory" | "GetNextItemInInventory" => self.inventory_walk(object(a, 0)?, name == "GetFirstItemInInventory"),
            // --- events and scripts ----------------------------------------------------
            "EventUserDefined" => {
                let e = ScriptEvent { integers: vec![int(a, 0)?], ..ScriptEvent::new(script_event::USER_DEFINED) };
                let h = self.runner.new_engine(Engine::Event(e));
                push(vec![Value::Engine(ENGINE_EVENT, h)])
            }
            "SignalEvent" => {
                let (target, h) = (object(a, 0)?, engine(a, 1, ENGINE_EVENT)?);
                let Some(Engine::Event(e)) = self.runner.engine_value(h).cloned() else { return Some(Answer::NotModelled("an event not made here")) };
                if self.kind_of(target).is_some() {
                    let from = if self.kind_of(me).is_some() { me } else { INVALID };
                    self.runner.signal(from, target, e);
                }
                void()
            }
            "GetUserDefinedEventNumber" => int_answer(match self.kind_of(me) {
                Some(_) => self.runner.server.state(me).map_or(0, |s| s.user_event),
                None => -1,
            }),
            "ExecuteScript" => {
                let (script, target, var) = (string(a, 0)?.to_ascii_lowercase(), object(a, 1)?, int(a, 2).unwrap_or(-1));
                self.execute_script(&script, target, var, vm)
            }
            "GetEnteringObject" | "GetClickingObject" => obj(match self.kind_of(me) {
                Some(kind::MODULE) => self.runner.server.module.records.entering,
                Some(kind::AREA | kind::TRIGGER | kind::ENCOUNTER | kind::AREA_OF_EFFECT | kind::DOOR | kind::PLACEABLE) => {
                    self.runner.server.state(me).map_or(INVALID, |s| s.records.entering)
                }
                _ => INVALID,
            }),
            // GetExitingObject: tsl-nwscript's creature_routines - only a module, an
            // area, a trigger, an area of effect or an encounter has one.
            "GetExitingObject" => {
                let module = self.runner.server.module.records.exiting;
                let state = self.runner.server.state(me).map_or(INVALID, |s| s.records.exiting);
                let kind = self.kind_of(me);
                let exiting = |_: usize| Some(Some(if kind == Some(kind::MODULE) { module } else { state }));
                obj(tsl_nwscript::commands::creature_routines::exiting_object(true, kind, exiting).unwrap_or(INVALID))
            }
            "GetModuleItemAcquired" => obj(self.runner.server.module.records.item_acquired),
            "GetModuleItemAcquiredFrom" => obj(self.runner.server.module.records.item_acquired_from),
            "GetModuleItemLost" => obj(self.runner.server.module.records.item_lost),
            "GetModuleItemLostBy" => obj(self.runner.server.module.records.item_lost_by),
            "GetLoadFromSaveGame" => int_answer(self.runner.server.load_from_save as i32),
            "GetModuleName" | "GetModuleFileName" => push(vec![Value::String(self.runner.server.module.name.clone())]),
            "DestroyObject" => {
                let (target, delay) = (object(a, 0)?, float(a, 1).unwrap_or(0.0));
                if self.kind_of(target).is_some() {
                    let no_fade = int(a, 2).unwrap_or(0) as u32;
                    let fade_ms = ftol(float(a, 3).unwrap_or(0.0) as f64 * 1000.0) as u32;
                    crate::client_update::set_fade(self.runner, target, tsl_objects::object::Fade::F230, no_fade);
                    crate::client_update::set_fade(self.runner, target, tsl_objects::object::Fade::Out, fade_ms);
                    let ms = ftol(delay as f64 * 1000.0) as u32;
                    // The event's data: 1 unless the hide-feedback flag (the fifth argument) is set.
                    let data = (int(a, 4).unwrap_or(0) == 0) as u32;
                    let s = self.server();
                    s.events.add_delta(&s.clock, 0, ms, me, target, events::kind::DESTROY_OBJECT, Data::Int(data));
                }
                void()
            }
            // --- the party and the player --------------------------------------------------
            // GetFirstPC: the character the player controls (the party's first, or
            // the one SetLeader made the leader), and the table's cursor back to the start.
            "GetFirstPC" => {
                self.runner.server.party.pc_cursor = 0;
                obj(match self.runner.server.player_override {
                    Some(id) => id,
                    None => Some(self.runner.server.party.controlled_creature()).filter(|&id| self.kind_of(id).is_some()).unwrap_or(INVALID),
                })
            }
            // GetNextPC: the table's members, in order (it doesn't test that
            // the NPC has a creature), two at most.
            "GetNextPC" => {
                let p = &mut self.runner.server.party;
                let found = (p.pc_cursor < p.member_cap())
                    .then(|| p.table.as_ref().and_then(|t| t.members.get(p.pc_cursor)).map(|m| p.creature_of_npc(m.npc as i32).unwrap_or(INVALID)))
                    .flatten();
                if found.is_some() {
                    p.pc_cursor += 1;
                }
                obj(found.filter(|&id| self.kind_of(id).is_some()).unwrap_or(INVALID))
            }
            "AddPartyMember" => {
                let (npc, id) = (int(a, 0)?, object(a, 1)?);
                int_answer(self.runner.add_party_member(npc, id) as i32)
            }
            // SpawnAvailableNPC(npc, location): the NPC's creature at the location.
            "SpawnAvailableNPC" => {
                let npc = int(a, 0)?;
                let (position, orientation) = self.runner.location(a, 1)?;
                obj(self.runner.spawn_available_npc(npc, position, orientation))
            }
            "RemovePartyMember" => int_answer(self.runner.remove_party_member(int(a, 0)?, false) as i32),
            "RemoveNPCFromPartyToBase" => int_answer(self.runner.remove_party_member(int(a, 0)?, true) as i32),
            // SetPartyLeader: CSWParty::SetLeader, which runs k_hen_leadchng on the
            // new first character, inside this script.
            "SetPartyLeader" => {
                let npc = int(a, 0)?;
                let found = npc < 0 || self.runner.server.party.creature_of_npc(npc).is_some_and(|c| self.runner.server.party.client_slots.contains(&c));
                if let Some(leader) = self.runner.set_party_leader(npc) {
                    self.execute_script(std::str::from_utf8(crate::load::LEADER_CHANGE).unwrap_or(""), leader, -1, vm);
                }
                int_answer(found as i32)
            }
            // SwitchPlayerCharacter: the player plays an NPC's creature
            // (or its own character for -1); the members are removed.
            "SwitchPlayerCharacter" => match self.runner.switch_player_character(int(a, 0)?) {
                Ok(answer) => int_answer(answer as i32),
                Err(_) => Answer::NotModelled("SwitchPlayerCharacter on a creature that isn't there (the game dereferences it)"),
            },
            "DisableHealthRegen" => {
                let value = int(a, 0)?;
                self.runner.server.party.disable_regen = value as u32;
                void()
            }
            "GetPartyAIStyle" => int_answer(self.runner.server.party.table.as_ref().map_or(0, |t| t.ai_state as i32)),
            "SetPartyAIStyle" => {
                let style = int(a, 0)?;
                if let Some(t) = self.runner.server.party.table.as_mut() {
                    t.ai_state = style as i64;
                }
                void()
            }
            "GetNPCAIStyle" => int_answer(self.creature(object(a, 0)?).map_or(0, |c| c.stats.ai_state as i32)),
            "SetNPCAIStyle" => {
                let (id, style) = (object(a, 0)?, int(a, 1)?);
                if self.creature(id).is_some()
                    && let Some(Thing::Creature(c)) = self.server().area.as_mut().and_then(|area| area.objects.get_mut(&ObjectId(id)))
                {
                    c.data.stats.ai_state = style as u16;
                }
                void()
            }
            // : the selectable byte of an available NPC.
            "SetNPCSelectability" => {
                let (npc, selectable) = (int(a, 0)?, int(a, 1)?);
                if let Some(entry) = usize::try_from(npc).ok().and_then(|i| self.server().party.table.as_mut()?.npcs.get_mut(i)).filter(|e| e.available) {
                    entry.selectable = selectable != 0;
                }
                void()
            }
            // : the player's pending input (none in the simulation).
            "GetUserActionsPending" => int_answer(0),
            "GetPartyMemberByIndex" => obj(self.party_index(int(a, 0)?)),
            "GetPartyLeader" => obj(self.party_index(0)),
            "GetPCSpeaker" => obj(INVALID),
            "GetPartyMemberCount" => int_answer(if self.runner.server.party.client_ready { self.runner.server.party.client_slots.len() as i32 } else { 0 }),
            "IsObjectPartyMember" => {
                let id = object(a, 0)?;
                int_answer((self.creature(id).is_some() && self.party_member(id)) as i32)
            }
            "GetIsPC" => {
                let id = object(a, 0)?;
                int_answer(self.creature(id).map_or(0, |c| c.stats.is_pc as i32))
            }
            "GetIsPlayerMadeCharacter" => {
                let id = object(a, 0)?;
                int_answer(self.creature(id).map_or(0, |c| (c.player_created != 0) as i32))
            }
            "IsNPCPartyMember" => {
                let npc = int(a, 0)?;
                let table = self.runner.server.party.table.as_ref();
                // A member, or the controlled NPC.
                int_answer(table.is_some_and(|t| t.members.iter().any(|m| m.npc == npc as i64) || (npc >= 0 && t.controlled_npc == npc as i64)) as i32)
            }
            "IsAvailableCreature" | "GetNPCSelectability" => {
                let npc = int(a, 0)?;
                let table = self.runner.server.party.table.as_ref();
                let entry = usize::try_from(npc).ok().and_then(|i| table?.npcs.get(i));
                int_answer(match (name, entry) {
                    ("IsAvailableCreature", Some(e)) => e.available as i32,
                    (_, Some(e)) => {
                        if e.available {
                            e.selectable as i32
                        } else {
                            -1
                        }
                    }
                    _ => 0,
                })
            }
            "GetSoloMode" => int_answer(self.runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode) as i32),
            "GetInfluence" => {
                let npc = int(a, 0)?;
                int_answer(crate::party_world::get_influence_value(self.runner, npc))
            }
            "GetItemPossessedBy" => {
                let (id, tag) = (object(a, 0)?, tags::tag_arg(string(a, 1)?));
                obj(self.item_possessed_by(id, &tag))
            }
            // --- creatures and objects' fields ---------------------------------------------
            "GetCommandable" => {
                let id = object(a, 0)?;
                int_answer(if self.placed(id).is_some() { self.runner.server.state(id).is_none_or(|s| s.commandable) as i32 } else { 0 })
            }
            "SetCommandable" => {
                let (v, id) = (int(a, 0)?, object(a, 1)?);
                if self.placed(id).is_some() {
                    self.server().state_mut(id).commandable = v != 0;
                }
                void()
            }
            "SetIsDestroyable" => {
                let (d, r, s) = (int(a, 0)?, int(a, 1)?, int(a, 2)?);
                if self.placed(me).is_some() {
                    let (d, r, s) = ((d != 0) as i32, (r != 0) as i32, (s != 0) as i32);
                    self.server().state_mut(me).destroyable = (d, r, s);
                    if let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(me))) {
                        c.data.is_destroyable = d as u32;
                        c.data.is_raiseable = r as u32;
                        c.data.dead_selectable = s as u32;
                    }
                }
                void()
            }
            "SetListening" => {
                let (id, v) = (object(a, 0)?, int(a, 1)?);
                if self.kind_of(id).is_some() {
                    self.server().state_mut(id).listening = v != 0;
                }
                void()
            }
            "SetListenPattern" => {
                let (id, pattern, n) = (object(a, 0)?, bytes(string(a, 1)?), int(a, 2)?);
                if self.kind_of(id).is_some() {
                    crate::listen::set_pattern(&mut self.server().state_mut(id).listen_patterns, &pattern, n);
                }
                void()
            }
            "GetIsListening" => int_answer(self.runner.server.state(object(a, 0)?).is_some_and(|s| s.listening) as i32),
            "GetIsEncounterCreature" => {
                let id = object(a, 0)?;
                let yes = self.runner.creature_of(id).is_some()
                    && crate::combat::field(self.runner, id, crate::encounters::CREATURE_ENCOUNTER) != INVALID;
                int_answer(yes as i32)
            }
            "GetIsConversationActive" => int_answer(0),
            "GetIsInConversation" => int_answer(0),
            "IsMeditating" => int_answer(0),
            "GetAttackTarget" | "GetAttemptedAttackTarget" => {
                let target = crate::combat::field(self.runner, me, tsl_combat::creature_field::ATTACK_TARGET);
                obj(if target == 0 { INVALID } else { target })
            }
            "GetLastHostileTarget" => {
                let target = crate::combat::field(self.runner, me, tsl_combat::creature_field::LAST_ATTACK_TARGET);
                obj(if target == 0 { INVALID } else { target })
            }
            "GetAttemptedSpellTarget" | "GetAttemptedMovementTarget" => obj(INVALID),
            "GetCurrentAction" => {
                let id = object(a, 0)?;
                if self.placed(id).is_none() {
                    return Some(int_answer(commands::actions::ACTION_INVALID));
                }
                let value = match self.runner.server.state(id) {
                    Some(s) => s.actions.current_action(),
                    None => commands::actions::ACTION_QUEUE_EMPTY,
                };
                int_answer(value)
            }
            // ClearAllActions: CSWSObject::ClearAllActions(1) on the calling object.
            "ClearAllActions" => {
                if me != INVALID && self.kind_of(me).is_some() {
                    self.runner.clear_all_actions(me, true);
                }
                void()
            }
            "GetReputation" => {
                let (source, target) = (object(a, 0)?, object(a, 1)?);
                if self.kind_of(target).is_none() {
                    return Some(int_answer(-1));
                }
                match self.reputation(target, source) {
                    Some(v) => int_answer(v),
                    None => Answer::NotModelled("a reputation the simulation can't work out"),
                }
            }
            "GetIsEnemy" | "GetIsFriend" | "GetIsNeutral" => {
                let (target, source) = (object(a, 0)?, object(a, 1)?);
                if self.placed(target).is_none() {
                    return Some(int_answer(0));
                }
                match self.reputation(target, source) {
                    Some(v) => int_answer(match name {
                        "GetIsEnemy" => v <= 10,
                        "GetIsFriend" => v >= 90,
                        _ => v > 10 && v < 90,
                    } as i32),
                    None => Answer::NotModelled("a reputation the simulation can't work out"),
                }
            }
            "GetStandardFaction" => int_answer(self.faction(object(a, 0)?).unwrap_or(-1)),
            "GetFactionEqual" => {
                let (x, y) = (object(a, 0)?, object(a, 1)?);
                int_answer(match self.faction(x) {
                    Some(f) => (self.faction(y) == Some(f)) as i32,
                    None => 0,
                })
            }
            // GetPlayerRestrictMode (legacy-hook's player_restrict_mode): for a party member,
            // the module's area's restrict mode.
            "GetPlayerRestrictMode" => {
                let id = object(a, 0)?;
                int_answer(if self.creature(id).is_some() && self.party_member(id) { self.runner.server.area_header.restrict_mode as i32 } else { 0 })
            }
            "SetPlayerRestrictMode" => {
                let mode = int(a, 0)?;
                if self.runner.server.area.is_some() {
                    if mode != 0 && self.runner.server.area_header.restrict_mode != mode as u32 {
                        self.unstealth_party();
                    }
                    self.runner.server.area_header.restrict_mode = mode as u32;
                }
                void()
            }
            // GetObjectPersonalSpace: a creature's pathfinding personal space (CREPERSPACE as
            // PostProcess read it), 0.0 for anything else.
            "GetObjectPersonalSpace" => match self.placed(object(a, 0)?) {
                Some(Thing::Creature(c)) if !c.pathfind.personal_space.is_nan() => push(vec![Value::Float(c.pathfind.personal_space)]),
                Some(Thing::Creature(_)) => Answer::NotModelled("a NaN personal space"),
                _ => push(vec![Value::Float(0.0)]),
            },
            // GetBlockingDoor: the calling creature's blocking door.
            "GetBlockingDoor" => obj(self.runner.creature_of(me).and(self.runner.server.state(me)).map_or(INVALID, |s| s.motion.blocking_door)),
            // GetIsOpen: a door's OpenState, a placeable's animation being "open"
            // (0x275b).
            "GetIsOpen" => int_answer(match self.placed(object(a, 0)?) {
                Some(Thing::Door(d)) => (d.open_state != 0) as i32,
                Some(Thing::Placeable(p)) => (p.object.animation == 0x275b) as i32,
                _ => 0,
            }),
            // GetIsDoorActionPossible: for a calling creature and a door without
            // Static: 0 open - closed by its animation and unlocked; 2 bash - not plot; 3 -
            // always. 1 (unlock: the security rank) and 4 (a power) aren't modelled.
            "GetIsDoorActionPossible" => {
                let (id, action) = (object(a, 0)?, int(a, 1)?);
                let usable = self.runner.creature_of(me).is_some();
                match self.placed(id) {
                    Some(Thing::Door(d)) if usable && d.is_static == 0 => match action {
                        0 => int_answer((d.object.animation == crate::walk::DOOR_CLOSED && d.locked == 0) as i32),
                        1 => int_answer((d.locked != 0 && d.key_required == 0 && self.runner.can_use_security(me)) as i32),
                        2 => int_answer((d.object.plot == 0) as i32),
                        3 => int_answer(1),
                        4 => int_answer((d.locked != 0 && d.object.plot == 0) as i32),
                        _ => int_answer(0),
                    },
                    _ => int_answer(0),
                }
            }
            // GetLocked / SetLocked: a door's or placeable's flag.
            // GetLastUsedBy: a placeable's user, the OnUsed event's caller.
            "GetLastUsedBy" => obj(match self.kind_of(me) {
                Some(kind::PLACEABLE) => self.runner.server.state(me).map_or(INVALID, |s| s.records.used_by),
                _ => INVALID,
            }),
            "GetLastOpenedBy" => {
                let who = match self.kind_of(me) {
                    Some(kind::PLACEABLE) => self
                        .runner
                        .server
                        .state(me)
                        .and_then(|s| s.handler_fields.get(&(tsl_events::handlers::placeable::field::LAST_OPENED.offset, 4)).copied())
                        .unwrap_or_else(|| self.runner.server.state(me).map_or(INVALID, |s| s.records.used_by)),
                    Some(kind::DOOR) => self
                        .runner
                        .server
                        .state(me)
                        .and_then(|s| s.handler_fields.get(&(tsl_events::handlers::door::field::LAST_USED.offset, 4)).copied())
                        .unwrap_or(INVALID),
                    Some(kind::STORE) => match self.placed(me) {
                        Some(Thing::Store(s)) => s.last_opener.0,
                        _ => INVALID,
                    },
                    _ => INVALID,
                };
                obj(if who == 0 { INVALID } else { who })
            }
            "GetLastClosedBy" => {
                let who = match self.kind_of(me) {
                    Some(kind::PLACEABLE) => self
                        .runner
                        .server
                        .state(me)
                        .and_then(|s| s.handler_fields.get(&(tsl_events::handlers::placeable::field::LAST_CLOSED.offset, 4)).copied())
                        .unwrap_or(INVALID),
                    Some(kind::DOOR) => self
                        .runner
                        .server
                        .state(me)
                        .and_then(|s| s.handler_fields.get(&(tsl_events::handlers::door::field::LAST_CLOSED.offset, 4)).copied())
                        .unwrap_or(INVALID),
                    _ => INVALID,
                };
                obj(if who == 0 { INVALID } else { who })
            }
            "GetLastPlayerDied" => {
                let mod_id = self.runner.server.module.id;
                let who = self
                    .runner
                    .server
                    .state(mod_id)
                    .and_then(|s| s.handler_fields.get(&(tsl_events::handlers::module::field::LAST_PLAYER_DIED.offset, 4)).copied())
                    .unwrap_or(INVALID);
                obj(if who == 0 { INVALID } else { who })
            }
            "GetLocked" => int_answer(match self.placed(object(a, 0)?) {
                Some(Thing::Door(d)) => d.locked as i32,
                Some(Thing::Placeable(p)) => p.locked as i32,
                _ => 0,
            }),
            "SetLocked" => {
                let (id, v) = (object(a, 0)?, int(a, 1)?);
                if self.kind_of(id).is_some()
                    && let Some(area) = self.server().area.as_mut()
                {
                    match area.objects.get_mut(&ObjectId(id)) {
                        Some(Thing::Door(d)) => d.locked = v as u32,
                        Some(Thing::Placeable(p)) => p.locked = v as u32,
                        _ => {}
                    }
                }
                void()
            }
            // GetDistanceBetween2D: x and y differences as floats, (x² + y²) at double
            // precision as a float, sqrt; 0.0 unless both exist.
            "GetDistanceBetween2D" => {
                let (x, y) = (object(a, 0)?, object(a, 1)?);
                match (self.kind_of(x), self.kind_of(y)) {
                    (Some(_), Some(_)) => match (self.position(x), self.position(y)) {
                        (Some(p), Some(q)) => {
                            let d = [commands::sub(p[0], q[0]), commands::sub(p[1], q[1]), 0.0];
                            push(vec![Value::Float((commands::dot_self(d) as f64).sqrt() as f32)])
                        }
                        _ => Answer::NotModelled("a distance to an object without a position"),
                    },
                    _ => push(vec![Value::Float(0.0)]),
                }
            }
            // GetIsPartyLeader: the client party's first character is it.
            "GetIsPartyLeader" => int_answer((self.party_index(0) == object(a, 0)?) as i32),
            "GetGender" => match self.creature(object(a, 0)?) {
                Some(c) => int_answer(c.stats.gender as i32),
                None => int_answer(-1),
            },
            "GetGoodEvilValue" => match self.creature(object(a, 0)?) {
                Some(c) => int_answer(c.stats.good_evil as i32),
                None => int_answer(0),
            },
            "SetGoodEvilValue" => {
                let (target, align) = (object(a, 0)?, int(a, 1)?);
                let clamped = align.clamp(0, 100) as u16;
                let mut is_pc = false;
                if let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|area| area.objects.get_mut(&ObjectId(target))) {
                    c.data.stats.good_evil = clamped;
                    is_pc = c.data.player_created != 0 || c.data.stats.is_pc != 0;
                }
                if is_pc {
                    commands::globals::set_value_number(&mut self.runner.server.globals, b"G_PC_Align_Val", clamped as u8);
                    let npcs: Vec<u32> = (0..12).filter_map(|n| self.runner.server.party.creature_of_npc(n)).collect();
                    for npc_id in npcs {
                        crate::party_world::refresh_companion_alignment(self.runner, npc_id);
                    }
                }
                void()
            }
            "AdjustCreatureAttributes" => {
                let (target, attr, amount) = (object(a, 0)?, int(a, 1)?, int(a, 2)?);
                // NWScript ABILITY_* order (STR=0, DEX=1, CON=2, INT=3, WIS=4, CHA=5)
                // maps to tsl-world ABILITIES order (Str=0, Dex=1, Int=2, Wis=3, Con=4, Cha=5).
                const ABILITY_MAP: [usize; 6] = [0, 1, 4, 2, 3, 5];
                if let Some(&slot) = usize::try_from(attr).ok().and_then(|i| ABILITY_MAP.get(i))
                    && let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|area| area.objects.get_mut(&ObjectId(target)))
                {
                    let cur = i32::from(c.data.stats.abilities[slot]);
                    let next = cur.saturating_add(amount).clamp(1, 255) as u8;
                    c.data.stats.abilities[slot] = next;
                    c.data.stats.rules.ability_modifiers[attr as usize] = (i32::from(next) - 10).div_euclid(2) as i8;
                }
                void()
            }
            "AdjustCreatureSkills" => {
                let (target, skill, amount) = (object(a, 0)?, int(a, 1)?, int(a, 2)?);
                if let Ok(idx) = usize::try_from(skill)
                    && idx < 32
                    && let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|area| area.objects.get_mut(&ObjectId(target)))
                {
                    let ranks = &mut c.data.stats.rules.skill_ranks;
                    if ranks.len() <= idx {
                        ranks.resize(idx + 1, 0);
                    }
                    ranks[idx] = i32::from(ranks[idx]).saturating_add(amount).clamp(0, 127) as i8;
                }
                void()
            }
            "SetForfeitConditions" => {
                let flags = int(a, 0)?;
                self.runner.server.presentation.forfeit_conditions = flags;
                if flags == 0 {
                    self.runner.server.presentation.last_forfeit_violation = 0;
                }
                void()
            }
            "GetLastForfeitViolation" => int_answer(self.runner.server.presentation.last_forfeit_violation),
            "DisableMap" => {
                let flag = if a.is_empty() { 0 } else { int(a, 0)? };
                self.runner.server.presentation.map_disabled = flag != 0;
                void()
            }
            "IsCreditSequenceInProgress" => int_answer(self.runner.server.presentation.credits_in_progress as i32),
            "SetTrapDetectedBy" => {
                let (trap, detector) = (object(a, 0)?, object(a, 1)?);
                if self.placed(trap).is_some() && self.placed(detector).is_some() {
                    let mut who = vec![detector];
                    if self.runner.party_member(detector) {
                        for &m in &self.runner.server.party.creatures {
                            if !who.contains(&m) {
                                who.push(m);
                            }
                        }
                    }
                    let found = &mut self.runner.server.state_mut(trap).trap_found_by;
                    for id in who {
                        if !found.contains(&id) {
                            found.push(id);
                        }
                    }
                    int_answer(1)
                } else {
                    int_answer(0)
                }
            }
            "IsRunning" => {
                let id = object(a, 0)?;
                let running = self.creature(id).is_some()
                    && self.runner.server.state(id).is_some_and(|s| s.motion.movement_state == 2 && s.actions.nodes.front().is_some_and(|n| n.kind == commands::actions::kind::MOVE_TO_POINT && (n.word(5) & 1) != 0));
                int_answer(running as i32)
            }
            "FaceObjectAwayFromObject" => {
                let (facer, away) = (object(a, 0)?, object(a, 1)?);
                if let (Some(fp), Some(ap)) = (self.position(facer), self.position(away)) {
                    let dx = fp[0] - ap[0];
                    let dy = fp[1] - ap[1];
                    let len = (dx * dx + dy * dy).sqrt();
                    if len > 1e-4
                        && let Some(t) = self.runner.server.area.as_mut().and_then(|area| area.objects.get_mut(&ObjectId(facer)))
                    {
                        t.object_mut().set_orientation([dx / len, dy / len, 0.0].map(f32::to_bits));
                    }
                }
                void()
            }
            "GetSpellForcePointCost" => {
                let spell = self.creature(me).map(|c| c.effect_fields.effect_spell_id).unwrap_or(-1);
                let cost = usize::try_from(spell)
                    .ok()
                    .and_then(|i| self.runner.server.rules.rule_tables.as_ref()?.spells.get(i))
                    .map_or(0, |s| s.force_cost as i32);
                int_answer(cost)
            }
            "GetAppearanceType" => int_answer(self.creature(object(a, 0)?).map_or(0, |c| c.appearance.appearance_type as i32)),
            "ChangeObjectAppearance" => {
                let target = object(a, 0)?;
                let appearance = int(a, 1)?;
                if appearance >= 0
                    && let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|area| area.objects.get_mut(&ObjectId(target)))
                    && c.data.is_disguised == 0
                {
                    c.data.stats.appearance_type = appearance as u16;
                    c.data.appearance.appearance_type = appearance as u16;
                }
                void()
            }
            "GetRacialType" => int_answer(self.creature(object(a, 0)?).map_or(0, |c| c.stats.race as i32)),
            "GetPlotFlag" => int_answer(self.placed(object(a, 0)?).is_some_and(|t| t.object().plot != 0) as i32),
            "GetMinOneHP" => int_answer(self.placed(object(a, 0)?).map_or(0, |t| t.object().min_one_hp as i32)),
            "GetAreaUnescapable" => int_answer(self.runner.server.area_header.unescapable as i32),
            "GetIsDay" => int_answer((self.runner.server.module.time_of_day == 1) as i32),
            "GetIsNight" => int_answer((self.runner.server.module.time_of_day == 2) as i32),
            "GetIsDawn" => int_answer((self.runner.server.module.time_of_day == 3) as i32),
            "GetIsDusk" => int_answer((self.runner.server.module.time_of_day == 4) as i32),
            "GetTimeHour" | "GetTimeMinute" | "GetTimeSecond" | "GetTimeMillisecond" => match self.runner.server.clock.now() {
                Some(t) => int_answer(match name {
                    "GetTimeHour" => t.hour,
                    "GetTimeMinute" => t.minute,
                    "GetTimeSecond" => t.second,
                    _ => t.millisecond,
                } as i32),
                None => Answer::NotModelled("a world timer without a day length"),
            },
            "HoursToSeconds" => push(vec![Value::Float(self.runner.server.clock.hours_to_seconds(int(a, 0)?))]),
            // --- rand --------------------------------------------------------------------
            "Random" => {
                let (seed, value) = random::random(self.runner.server.rand_seed, int(a, 0)?);
                if let Some(seed) = seed {
                    self.server().rand_seed = seed;
                }
                int_answer(value)
            }
            "d2" | "d3" | "d4" | "d6" | "d8" | "d10" | "d12" | "d20" | "d100" => {
                let sides: i32 = name[1..].parse().ok()?;
                let count = if a.is_empty() { 1 } else { int(a, 0)? };
                let (seed, total) = random::dice(self.runner.server.rand_seed, count, sides);
                if let Some(seed) = seed {
                    self.server().rand_seed = seed;
                }
                int_answer(total)
            }
            // --- printing and the client: no effect on the server --------------------------------
            "PrintString" | "PrintInteger" | "PrintFloat" | "PrintObject" | "PrintVector" | "AurPostString"
            | "DisplayFeedBackText" => void(),
            // SetOrientOnClick(oObject, nFlag): writes creature
            // (`not_reorienting`: 1 = orient on click, 0 = stay oriented as placed, e.g. seated Atton).
            "SetOrientOnClick" => {
                let (target, flag) = (object(a, 0)?, int(a, 1)?);
                if let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|area| area.objects.get_mut(&ObjectId(target))) {
                    c.data.not_reorienting = flag as u32;
                }
                void()
            }
            "ShowPartySelectionGUI" => {
                crate::galaxy::show_party_selection(self.runner, a);
                void()
            }
            // The cutscene routines (cutscene.rs): the client's fade, input lock and cameras.
            "SetGlobalFadeIn" | "SetGlobalFadeOut" | "SetFadeUntilScript" | "HoldWorldFadeInForDialog" | "NoClicksFor" | "SetInputClass"
            | "SetCameraMode" | "SetDialogPlaceableCamera" | "PlayRoomAnimation" => {
                let dialog_state = self.runner.server.dialogue.gui_state != 0;
                let s = self.server();
                // SetCameraMode(oPlayer, nMode): the mode is the second argument.
                let args: Vec<Value> = if name == "SetCameraMode" { a.iter().skip(1).cloned().collect() } else { a.to_vec() };
                let Server { cutscene, clock, dialogue, .. } = s;
                cutscene.routine(clock, name, &args, dialog_state)?;
                if name == "SetDialogPlaceableCamera"
                    && dialog_state
                    && let Some(q) = dialogue.gui_feed.as_mut()
                {
                    q.push_back(crate::dialogue::GuiArrival::PlaceableCamera { id: int(&args, 0)?, effect: -1 });
                }
                void()
            }
            // SetCameraFacing: a 0x16 action for a creature that takes commands.
            "SetCameraFacing" => {
                let angle = crate::cutscene::camera_facing_params(float(a, 0)?);
                let me = self.self_object;
                if matches!(self.runner.object_kind(me), Some(kind::CREATURE)) && self.runner.commandable(me) {
                    use crate::actions::Param;
                    let params = vec![Param::Int(1), Param::Float(angle), Param::Float(0.0), Param::Float(0.0), Param::Int(0)];
                    self.server().state_mut(me).actions.add(crate::cutscene::ORIENT_CAMERA, tsl_nwscript::commands::actions::GROUP_NEW, params);
                }
                void()
            }
            // The lightsaber's glow: the client's alone (its handler only reaches the client creature).
            "SetLightsaberPowered" => void(),
            "ShipBuild" => int_answer(1),
            "GetIsXBox" | "GetCheatCode" => int_answer(0),
            // --- actions: the queue's nodes ----------------------------------------------------
            n if crate::actions::is_action_routine(n) => self.action_routine(n, a, None),
            _ => Answer::NotModelled("not modelled"),
        })
    }

    /// ExecuteScript(script, target, var): the script runs now, inside this one
    /// for the target, with GetRunScriptVar answering `var`.
    pub(crate) fn execute_script(&mut self, script: &str, target: u32, var: i32, vm: &mut Vm<'_>) -> Answer {
        if !self.observer.nested(script) {
            return void();
        }
        // Classic-mode Consular / Jedi Support AI (AISTATE = 13 / 0x0d) live combat hook:
        // routes party Force casters through `tsl_ai::jedi_support::choose_jedi_support_action`
        // when `!classic_vanilla_only`, leaving vanilla mode, styles 9/11/12, non-Force style 13
        // Grenadiers, and non-combat events untouched on retail `k_ai_master`.
        if script.eq_ignore_ascii_case("k_ai_master")
            && crate::ai::try_jedi_support_combat_round(self.runner, target, var)
        {
            return void();
        }
        let Some(ncs) = self.runner.scripts.get(&self.runner.server, script) else {
            *self.runner.stats.missing_scripts.entry(script.to_string()).or_default() += 1;
            return void();
        };
        let saved = self.runner.server.run_script_var;
        self.runner.server.run_script_var = var;
        let info = RunInfo { script: script.to_string(), self_object: target, start: 0, depth: self.runner.depth };
        let (result, executed) = self.runner.execute(&ncs, info, None, self.observer, vm.instructions_executed());
        vm.set_instructions_executed(executed);
        self.runner.server.run_script_var = saved;
        let _ = result;
        void()
    }

    /// GetItemPossessedBy: the tag among a creature's items (a party member's are
    /// the party's) and then its equipped items; a placeable's items; a container's.
    fn item_possessed_by(&self, id: u32, tag: &[u8]) -> u32 {
        fn within(items: &[Item], tag: &[u8]) -> Option<u32> {
            for item in items {
                if item.object.tag == tag {
                    return Some(item.object.id.0);
                }
                if let Some(found) = within(&item.contents, tag) {
                    return Some(found);
                }
            }
            None
        }
        let s = &self.runner.server;
        match self.placed(id) {
            Some(Thing::Creature(c)) => {
                let items = if self.party_member(id) { &s.party.items } else { &c.data.inventory };
                within(items, tag)
                    .or_else(|| c.data.equipment.iter().map(|(_, i)| i).find(|i| i.object.tag == tag).map(|i| i.object.id.0))
                    .unwrap_or(INVALID)
            }
            Some(Thing::Placeable(p)) => {
                if p.has_inventory != 0 {
                    within(&p.inventory, tag).unwrap_or(INVALID)
                } else {
                    INVALID
                }
            }
            _ => match find_item(s, id) {
                Some(item) => within(&item.contents, tag).unwrap_or(INVALID),
                None => INVALID,
            },
        }
    }

    /// GetFirstItemInInventory / GetNextItemInInventory: a creature's (a party
    /// member's are the party's) or placeable's walk through its items (commands::inventory)
    /// a store's finds nothing.
    fn inventory_walk(&mut self, id: u32, first: bool) -> Answer {
        let is_party = self.party_member(id);
        let walk = self.runner.server.state(id).map(|s| s.inventory_walk).unwrap_or_default();
        let step_result = {
            let main: &[Item] = match self.placed(id) {
                Some(Thing::Creature(c)) => {
                    if is_party {
                        &self.runner.server.party.items
                    } else {
                        &c.data.inventory
                    }
                }
                Some(Thing::Placeable(p)) => &p.inventory,
                Some(_) => return obj(INVALID),
                None => {
                    return match self.kind_of(id) {
                        Some(kind::ITEM) => Answer::NotModelled("a container's own walk"),
                        _ => obj(INVALID),
                    };
                }
            };
            inventory::step(&SimItems { main }, MAIN_LIST, walk, first)
        };
        match step_result {
            Some((found, walk)) => {
                self.server().state_mut(id).inventory_walk = walk;
                obj(found)
            }
            None => Answer::NotModelled("an inventory walk past a missing list"),
        }
    }

    /// GetFactionOfObject: a creature's, door's, encounter's, placeable's or
    /// trigger's faction.
    fn faction(&self, id: u32) -> Option<i32> {
        Some(match self.placed(id)? {
            Thing::Creature(c) => c.data.stats.faction as i32,
            Thing::Door(d) => d.faction as i32,
            Thing::Encounter(e) => e.faction as i32,
            Thing::Placeable(p) => p.faction as i32,
            Thing::Trigger(t) => t.faction as i32,
            _ => return None,
        })
    }

    /// GetReputation (commands::factions) of `target` towards `source`.
    fn reputation(&self, target: u32, source: u32) -> Option<i32> {
        commands::factions::reputation(&self.runner.server.factions, &SimObjects(self), target, source, -1, 0)
    }

    /// The area's list as the searches see it.
    fn placed_list(&self) -> Vec<nearest::Placed> {
        let Some(area) = self.runner.server.area.as_ref() else { return Vec::new() };
        let hide_party = self.runner.server.player_override.is_some();
        let party = &self.runner.server.party.creatures;
        area.list
            .iter()
            .filter(|id| !hide_party || !party.contains(&id.0))
            .map(|id| nearest::Placed { id: id.0, at: area.get(*id).map(|t| t.object().position()) })
            .collect()
    }

    /// The GetNearest* walk from `target` (an object above an area, found in its area's list).
    fn nearest(&self, target: u32, nth: i32, wanted: &dyn Fn(u32, &Thing) -> Option<bool>) -> Answer {
        let Ok(nth) = usize::try_from(nth) else { return Answer::NotModelled("an nth below 1") };
        if nth == 0 {
            return Answer::NotModelled("an nth below 1");
        }
        let Some(origin) = self.position(target) else { return obj(INVALID) };
        let list = self.placed_list();
        let Some(Some(from)) = nearest::first_index_by_x(&list, origin[0]) else { return obj(INVALID) };
        let Some(start) = (from..list.len()).find(|&i| list[i].id == target) else { return obj(INVALID) };
        let area = self.runner.server.area.as_ref();
        let matches = |i: usize| -> Option<bool> {
            let id = list[i].id;
            let thing = area?.get(ObjectId(id))?;
            wanted(id, thing)
        };
        match nearest::walk(&list, origin, start, nth, matches) {
            Some(id) => obj(id),
            None => Answer::NotModelled("a nearest-object criterion"),
        }
    }

    fn nearest_creature(&self, target: u32, nth: i32, criteria: [(i32, i32); 3]) -> Answer {
        let rules = &self.runner.server.rules;
        let target_is_creature = self.creature(target).is_some();
        let wanted = |id: u32, t: &Thing| -> Option<bool> {
            let Thing::Creature(c) = t else { return Some(false) };
            // The target's visible-list entry for the candidate (perception.rs), as the runtime
            // reads it: no entry is neither seen nor heard.
            let entry = self.runner.server.state(target).and_then(|s| s.perception.entry(id));
            let seen_heard = entry.map_or((0, 0), |e| (e.seen() as u8, e.heard() as u8));
            let candidate = SimCandidate { c: &c.data, target_is_creature, seen_heard, rules, reputation: &|| self.reputation(id, target) };
            let matched = nearest::creature_matches(&candidate, &criteria);
            if call_trace_wants(self.self_object) {
                eprintln!("call {:#x} GetNearestCreature candidate {id:#x}: seen {} heard {} (entry {}), reputation {:?}, criteria {criteria:?} -> {matched:?}", self.self_object, seen_heard.0, seen_heard.1, entry.is_some(), self.reputation(id, target));
            }
            matched
        };
        self.nearest(target, nth, &wanted)
    }

    /// GetFirstObjectInShape / GetNextObjectInShape: the module's area (the only one
    /// here), while the player's creature exists; the walk and the shape tests are
    /// commands::shape's. The caller's position replaces the origin for the spell cylinder
    /// and the spell cone.
    fn object_in_shape(&mut self, a: &[Value], first: bool) -> Answer {
        use commands::shape;
        let (Some(shape_kind), Some(size)) = (int(a, 0), float(a, 1)) else { return Answer::NotModelled("shape arguments") };
        let Some(center) = engine(a, 2, ENGINE_LOCATION).and_then(|h| match self.runner.engine_value(h) {
            Some(Engine::Location { position, .. }) => Some(*position),
            _ => None,
        }) else {
            return Answer::NotModelled("a location argument");
        };
        let (Some(filter), Some(ox), Some(oy), Some(oz)) = (int(a, 4), float(a, 5), float(a, 6), float(a, 7)) else {
            return Answer::NotModelled("shape arguments");
        };
        let mut origin = [ox, oy, oz];
        let me = self.self_object;
        // The caster is always an object in the game; one the simulation doesn't have (the runtime
        // arena fighters) leaves the area's list and the origin unlike the game's: left to the
        // recording, as the spell routines of such casters are.
        if self.kind_of(me).is_none() {
            return Answer::NotModelled("a shape search by a caller the simulation doesn't have");
        }
        if matches!(shape_kind, shape::SPELLCYLINDER | shape::SPELLCONE) {
            match self.position(me) {
                Some(p) => origin = p,
                None => return Answer::NotModelled("a shape search run by an object without a position"),
            }
        }
        let player = crate::dialogue::player_creature(self.runner);
        if player == INVALID || self.creature(player).is_none() || self.runner.server.area.is_none() {
            return obj(INVALID);
        }
        let area_id = self.runner.server.area_id();
        let list = self.placed_list();
        let kinds: Vec<u8> = list.iter().map(|p| self.runner.object_kind(p.id).unwrap_or(0)).collect();
        let last = self.runner.server.state(area_id).map_or(0, |s| s.area_walk);
        let query = shape::Query { shape: shape_kind, size, center, origin, filter };
        let start = if first { shape::Start::First } else { shape::Start::After(last) };
        match shape::search(&list, &kinds, start, &query) {
            None => Answer::NotModelled("an object-list entry the shape search can't read"),
            Some(None) => obj(INVALID),
            Some(Some(i)) => {
                self.server().state_mut(area_id).area_walk = i as i32;
                obj(list[i].id)
            }
        }
    }

    /// GetFirstObjectInArea / GetNextObjectInArea: the area passed, else the
    /// caller's; the walk's index restarts or moves on, then on past each
    /// object of a type the filter's bits don't take.
    fn object_in_area(&mut self, area_arg: u32, filter: i32, first: bool) -> Answer {
        let me = self.self_object;
        let area_id = self.runner.server.area_id();
        let area = if self.kind_of(area_arg) == Some(kind::AREA) {
            area_arg
        } else {
            match self.kind_of(me) {
                Some(kind::AREA) => me,
                Some(k) if k >= kind::CREATURE => self.placed(me).map_or(INVALID, |t| t.object().area.0),
                _ => INVALID,
            }
        };
        if area == INVALID || area != area_id {
            return obj(INVALID);
        }
        let hide_party = self.runner.server.player_override.is_some();
        let mut index = if first { 0 } else { self.runner.server.state(area_id).map_or(0, |s| s.area_walk).wrapping_add(1) };
        let result = {
            let party = &self.runner.server.party.creatures;
            let area_list = self.runner.server.area.as_ref().map(|a| a.list.as_slice()).unwrap_or(&[]);
            if !hide_party {
                loop {
                    let found = usize::try_from(index).ok().and_then(|i| area_list.get(i)).map(|o| o.0);
                    let Some(id) = found else {
                        break None;
                    };
                    let k = self.runner.object_kind(id).unwrap_or(0);
                    if k == 0 || commands::area_kind_wanted(filter, k) {
                        break Some(id);
                    }
                    index += 1;
                }
            } else {
                let mut seen = 0i32;
                let mut hit = None;
                for o in area_list {
                    if party.contains(&o.0) {
                        continue;
                    }
                    if seen >= index {
                        let k = self.runner.object_kind(o.0).unwrap_or(0);
                        if k == 0 || commands::area_kind_wanted(filter, k) {
                            index = seen;
                            hit = Some(o.0);
                            break;
                        }
                    }
                    seen += 1;
                }
                if hit.is_none() {
                    index = seen.max(index);
                }
                hit
            }
        };
        self.server().state_mut(area_id).area_walk = index;
        obj(result.unwrap_or(INVALID))
    }
}

/// A creature as GetNearestCreature's criteria see it in the simulation: race from its stats;
/// classes not modelled (unsure); no effects on it; reputation not modelled (unsure); the
/// target's perception of it from its visible list.
pub(crate) struct SimCandidate<'a> {
    pub(crate) c: &'a tsl_world::Creature,
    pub(crate) target_is_creature: bool,
    /// The target's (seen, heard) bits for it.
    pub(crate) seen_heard: (u8, u8),
    pub(crate) rules: &'a tsl_world::rules::TableSet,
    /// Its reputation of the search's target.
    pub(crate) reputation: &'a dyn Fn() -> Option<i32>,
}

/// The simulation's objects as reputation reads them.
struct SimObjects<'a, 'b>(&'a Host<'b>);

impl commands::factions::Objects for SimObjects<'_, '_> {
    fn exists(&self, id: u32) -> Option<bool> {
        Some(self.0.kind_of(id).is_some())
    }

    fn creator(&self, id: u32) -> Option<Option<u32>> {
        Some(match self.0.placed(id) {
            Some(Thing::AreaOfEffect(a)) => Some(a.creator),
            _ => None,
        })
    }

    fn faction(&self, id: u32) -> Option<Option<i32>> {
        Some(self.0.faction(id))
    }

    fn creature(&self, id: u32) -> Option<Option<bool>> {
        Some(self.0.creature(id).map(|_| self.0.party_member(id)))
    }

    fn faction_holder(&self, id: u32) -> Option<bool> {
        Some(matches!(self.0.placed(id), Some(Thing::Placeable(_) | Thing::Encounter(_) | Thing::Door(_) | Thing::Trigger(_))))
    }
}

impl nearest::Candidate for SimCandidate<'_> {
    fn any_race(&self) -> Option<i32> {
        // CSWRules, the race count: "any" is the value past the last race.
        use tsl_world::rules::Rules;
        Some(self.rules.race_count() as i32)
    }

    fn race(&self) -> Option<i32> {
        Some(self.c.stats.race as i32)
    }

    fn is_pc(&self) -> Option<i32> {
        Some(self.c.stats.is_pc as i32)
    }

    fn class_count(&self) -> Option<u8> {
        None
    }

    fn class(&self, _: usize) -> Option<u8> {
        None
    }

    fn reputation(&self) -> Option<i32> {
        (self.reputation)()
    }

    fn has_spell_effect(&self, _: i32) -> Option<bool> {
        Some(false)
    }

    fn perceived(&self) -> Option<Option<(u8, u8)>> {
        Some(self.target_is_creature.then_some(self.seen_heard))
    }

    /// GetDead (never a party member, else CSWSObject::GetDead : below -9 for a
    /// creature with the player's flag, below 1 for any other) or a party member
    /// at 0 or below (GetCurrentHitPoints(0)).
    fn gone(&self) -> Option<bool> {
        let o = &self.c.object;
        let hp = (o.current_hp as u16).wrapping_add(o.bonus_hp as u16) as i16;
        let party = self.c.party_member != 0;
        Some((!party && crate::area::object_get_dead(hp, self.c.stats.is_pc != 0)) || (party && hp <= 0))
    }
}

/// _ftol: truncates; NaN and out-of-range values give INT_MIN.
pub fn ftol(x: f64) -> i32 {
    if x.is_nan() || x >= 2_147_483_648.0 || x < -2_147_483_648.0 { i32::MIN } else { x.trunc() as i32 }
}

/// The main list's handle in `SimItems` (a container's is its id + 2).
const MAIN_LIST: usize = 1;

/// A holder's items as the inventory walk reads them.
struct SimItems<'a> {
    main: &'a [Item],
}

impl SimItems<'_> {
    fn find(items: &[Item], id: u32) -> Option<&Item> {
        for item in items {
            if item.object.id.0 == id {
                return Some(item);
            }
            if let Some(found) = Self::find(&item.contents, id) {
                return Some(found);
            }
        }
        None
    }

    fn list(&self, list: usize) -> Option<&[Item]> {
        if list == MAIN_LIST {
            return Some(self.main);
        }
        Some(&Self::find(self.main, (list - 2) as u32)?.contents)
    }
}

impl inventory::Items for SimItems<'_> {
    fn bag_list(&self, bag: u32) -> Option<Option<usize>> {
        Some(Self::find(self.main, bag).filter(|i| !i.contents.is_empty()).map(|_| bag as usize + 2))
    }

    fn len(&self, list: usize) -> u32 {
        self.list(list).map_or(0, |l| l.len() as u32)
    }

    fn item(&self, list: usize, index: u16) -> Option<Option<(u32, bool)>> {
        let item = self.list(list).and_then(|l| l.get(index as usize));
        Some(item.map(|i| (i.object.id.0, !i.contents.is_empty())))
    }
}
