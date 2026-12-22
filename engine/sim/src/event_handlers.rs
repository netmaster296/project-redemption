//! The event's data is the simulation's (`events::Data`); the standalone flow read it as the game's: a
//! CScriptEvent, a situation, an effect (its id and type), a spell impact record (as
//! creature_events.rs builds it), a feedback message (its type and integers), a number. A melee
//! attack's record isn't kept (the simulation holds the attacker and the attack's index): the
//! lift sees a record of zeros and the attack's type and mode aren't written.

use tsl_events::handlers::item::{self as item_handler, ItemCall, ItemQuery};
use tsl_events::handlers::trap::{self, TrapCall, TrapQuery};
use tsl_events::handlers::{self, Call, Field, Host, NO_OBJECT, Query, Script, area, door, encounter, module, object, placeable, small, trigger};
use tsl_items::World as _;
use tsl_nwscript::commands::{INVALID, kind};
use tsl_world::ObjectId;

use crate::area::Thing;
use crate::events::{Data, Event, Situation, kind as ai};
use crate::script::{Observer, Runner};

/// Whether the lifts take an object of this type's events: every type but the creature's
/// (creature_events.rs).
pub fn is_handled_event(k: u8) -> bool {
    matches!(
        k,
        kind::PLACEABLE | kind::AREA | kind::MODULE | kind::ENCOUNTER | kind::STORE | kind::AREA_OF_EFFECT | kind::DOOR | kind::TRIGGER | kind::WAYPOINT | kind::ITEM | kind::SOUND
    )
}

/// The simulation's data an event carried, for the calls that hand it on.
enum Carried {
    None,
    Situation(Box<Situation>),
    Effect(Box<tsl_rules::game_effect::GameEffect>),
    Impact(Box<tsl_combat::cast::Impact>),
}

/// The event's data as the lifts read it, whether the record is the game's (false: a melee
/// attack's, which the simulation doesn't keep), and what it carries.
fn read_data(data: Data) -> (handlers::Data, bool, Carried) {
    match data {
        Data::None => (handlers::Data::none(), true, Carried::None),
        Data::Script(e) => (handlers::Data::script(e), true, Carried::None),
        Data::Situation(s) => (handlers::Data::word(1), true, Carried::Situation(s)),
        Data::Int(v) => (handlers::Data::word(v), true, Carried::None),
        // SpawnBodyBag's record (create::body_bag): the bag's id at +0, the position's floats at +4.
        Data::BodyBag(bag, position) => (handlers::Data { word: 1, script: None, words: vec![bag, position[0], position[1], position[2]] }, true, Carried::None),
        Data::Attack(..) => (handlers::Data::word(1), false, Carried::None),
        Data::Effect(e) => (handlers::Data { word: 1, script: None, words: vec![e.id as u32, (e.id >> 32) as u32, e.kind as u32] }, true, Carried::Effect(e)),
        // A CSWSCCMessageData: its type (the first short) and integers, as a script event's.
        Data::Message(m) => {
            let event = tsl_events::ScriptEvent { integers: m.ints.iter().map(|&v| v as i32).collect(), objects: m.objects.clone(), ..tsl_events::ScriptEvent::new(m.kind as u16) };
            (handlers::Data::script(event), true, Carried::None)
        }
        Data::Impact(i) => {
            let mut words = vec![0u32; 0xc];
            words[0] = i.spell;
            words[1] = i.caster;
            words[2] = i.target;
            words[3] = i.object;
            for (k, v) in i.position.iter().enumerate() {
                words[4 + k] = v.to_bits();
            }
            words[11] = i.cost as u32;
            (handlers::Data { word: 1, script: None, words }, true, Carried::Impact(i))
        }
    }
}

/// An event to an object of type `k` (not a creature): its handler's lift.
pub fn deliver(runner: &mut Runner, event: Event, k: u8, observer: &mut dyn Observer) {
    // A trap event (script event 0x1a: the mine's blast attempt after its 3 s, or an opening's) for a door whose trap is already spent:
    // the handler returns at its TrapFlag test and nothing happens; say so.
    if k == kind::DOOR
        && event.kind == ai::SIGNAL_EVENT
        && let Data::Script(s) = &event.data
        && s.kind == 0x1a
        && s.integer(4) == 0
        && matches!(runner.thing(event.object), Some(Thing::Door(d)) if d.trap_flag == 0)
    {
        let who = crate::action_log::who(runner, event.object);
        let blast = s.integer(2) != 0 && s.integer(1) == 0;
        crate::action_log::note(runner, format!("{who} trap event 0x1a ({}): its trap is already spent: nothing happens", if blast { "a mine's blast attempt" } else { "OnTrapTriggered" }));
    }
    // A melee attack's record is the attacker's attack data (CSWSCombatAttackData, the event carries its
    // pointer): the words the handler reads (0x20 of them: the weapon byte, the mode, the
    // type ) are the round's, while the round still holds the attack.
    let attack = match &event.data {
        Data::Attack(c, a) => runner.creature_of(*c).map(|c| (0..0x20).map(|i| c.data.combat_round.attack_get(*a, i * 4, 4)).collect::<Vec<u32>>()),
        _ => None,
    };
    let (mut data, mut record_known, carried) = read_data(event.data);
    if let Some(words) = attack {
        data.words = words;
        record_known = true;
        if std::env::var_os("TSL_COMBAT_TRACE").is_some() {
            eprintln!("combat: the melee attack on {:#x} from {:#x}: weapon byte {:#x}, mode {:#x}, type {:#x}", event.object, event.caller, data.byte(0x3a), data.byte(0x3b), data.short(0x64));
        }
    }
    let e = handlers::Event { kind: event.kind, caller: event.caller, data, day: event.day, time: event.time };
    if k == kind::ITEM {
        let mut items = crate::items::SimItems::new(runner);
        items.pin_possessor(event.object);
        let mut h = SimItem { items, observer, id: event.object, carried, creature: INVALID, failed: false };
        item_handler::event_handler(&mut h, &e);
        return;
    }
    let mut h = SimHandler { runner, observer, object: event.object, kind: k, event: event.kind, carried, record_known };
    match k {
        kind::PLACEABLE => placeable::event_handler(&mut h, &e),
        kind::AREA => area::event_handler(&mut h, &e),
        kind::MODULE => module::event_handler(&mut h, &e),
        kind::ENCOUNTER => encounter::event_handler(&mut h, &e),
        kind::STORE => small::store(&mut h, &e),
        kind::AREA_OF_EFFECT => small::area_of_effect(&mut h, &e),
        kind::DOOR => door::event_handler(&mut h, &e),
        kind::TRIGGER => trigger::event_handler(&mut h, &e),
        kind::WAYPOINT => small::waypoint(&mut h, &e),
        _ => {}
    }
}

/// A script event to its object's standalone handler (`standalone(k)` must hold): `deliver` with a
/// SIGNAL_EVENT.
pub fn signal(runner: &mut Runner, observer: &mut dyn Observer, object: u32, k: u8, caller: u32, e: &tsl_events::ScriptEvent, when: (u32, u32)) {
    let event = Event { day: when.0, time: when.1, caller, object, kind: ai::SIGNAL_EVENT, data: Data::Script(e.clone()) };
    deliver(runner, event, k, observer);
}

pub(crate) fn dead(runner: &Runner, id: u32) -> bool {
    if runner.creature_of(id).is_some() && runner.party_member(id) {
        return false;
    }
    let pc = runner.creature_of(id).is_some_and(|c| c.data.stats.is_pc != 0);
    crate::area::object_get_dead(hit_points(runner, id), pc)
}

/// GetCurrentHitPoints(0): the current and bonus hit points, as a short.
fn hit_points(runner: &Runner, id: u32) -> i16 {
    runner.thing(id).map_or(0, |t| {
        let o = t.object();
        (o.current_hp as u16).wrapping_add(o.bonus_hp as u16) as i16
    })
}

/// The handler's view of the simulation.
pub struct SimHandler<'a> {
    pub runner: &'a mut Runner,
    pub observer: &'a mut dyn Observer,
    pub object: u32,
    pub kind: u8,
    /// The event's kind (a door's OnClosed and OnMeleeAttacked run as `action_script`).
    event: u32,
    carried: Carried,
    /// The event's record is the game's (false: a melee attack's, which isn't kept).
    record_known: bool,
}

/// Where a field the simulation keeps elsewhere lives.
enum Slot {
    UserEvent,
    Entering,
    Exiting,
    ItemAcquired,
    ItemAcquiredFrom,
    ItemLost,
    ItemLostBy,
    UsedBy,
    Opener,
    Destroyable,
    /// A field of the object's own struct (a door's, trigger's or placeable's).
    Own,
    /// The conversation's fields (dialogue.rs): the speaker, the listen number, the argument.
    Speaker,
    ListenNumber,
    DialogArgument,
    /// The object's own handler fields.
    Other,
}

impl SimHandler<'_> {
    fn slot(&self, f: Field) -> Slot {
        let o = f.offset;
        match self.kind {
            kind::AREA if o == area::field::USER_DEFINED_EVENT.offset => Slot::UserEvent,
            kind::AREA if o == area::field::LAST_ENTERED.offset => Slot::Entering,
            kind::AREA if o == area::field::LAST_EXITED.offset => Slot::Exiting,
            kind::MODULE if o == module::field::USER_DEFINED_EVENT.offset => Slot::UserEvent,
            kind::MODULE if o == module::field::LAST_ENTERED.offset => Slot::Entering,
            kind::MODULE if o == module::field::LAST_EXITED.offset => Slot::Exiting,
            kind::MODULE if o == module::field::ITEM_ACQUIRED.offset => Slot::ItemAcquired,
            kind::MODULE if o == module::field::ITEM_ACQUIRED_FROM.offset => Slot::ItemAcquiredFrom,
            kind::MODULE if o == module::field::ITEM_LOST.offset => Slot::ItemLost,
            kind::MODULE if o == module::field::ITEM_LOST_BY.offset => Slot::ItemLostBy,
            kind::ENCOUNTER if o == encounter::field::USER_DEFINED_EVENT.offset => Slot::UserEvent,
            kind::ENCOUNTER if o == encounter::field::LAST_ENTERED.offset => Slot::Entering,
            kind::ENCOUNTER if o == encounter::field::LAST_EXITED.offset => Slot::Exiting,
            kind::AREA_OF_EFFECT if o == small::aoe_field::LAST_ENTERED.offset => Slot::Entering,
            kind::AREA_OF_EFFECT if o == small::aoe_field::LAST_EXITED.offset => Slot::Exiting,
            kind::STORE if o == small::store_field::LAST_OPENER.offset => Slot::Opener,
            kind::PLACEABLE if o == placeable::field::LAST_USED.offset => Slot::UsedBy,
            // GetEnteringObject / GetClickingObject's fields.
            kind::PLACEABLE if o == placeable::field::LAST_TRAP_USER.offset => Slot::Entering,
            kind::DOOR if o == door::field::LAST_USED.offset => Slot::Entering,
            kind::TRIGGER if o == trigger::field::LAST_ENTERED.offset => Slot::Entering,
            kind::TRIGGER if o == trigger::field::LAST_EXITED.offset => Slot::Exiting,
            kind::PLACEABLE | kind::DOOR | kind::TRIGGER if self.own(f).is_some() => Slot::Own,
            kind::PLACEABLE | kind::DOOR if o == object::LAST_SPEAKER.offset => Slot::Speaker,
            kind::PLACEABLE | kind::DOOR if o == object::LISTEN_NUMBER.offset => Slot::ListenNumber,
            kind::PLACEABLE | kind::DOOR if o == object::CONVERSATION_ARGUMENT.offset => Slot::DialogArgument,
            kind::PLACEABLE | kind::STORE | kind::AREA_OF_EFFECT | kind::DOOR | kind::TRIGGER if o == object::USER_DEFINED_EVENT.offset => Slot::UserEvent,
            kind::PLACEABLE | kind::STORE | kind::AREA_OF_EFFECT | kind::DOOR | kind::TRIGGER | kind::WAYPOINT if o == object::DESTROYABLE.offset => Slot::Destroyable,
            _ => Slot::Other,
        }
    }

    fn thing_mut(&mut self) -> Option<&mut Thing> {
        self.runner.server.area.as_mut()?.objects.get_mut(&ObjectId(self.object))
    }

    /// A field of the door's, trigger's or placeable's own struct: its value.
    fn own(&self, f: Field) -> Option<u32> {
        let o = f.offset;
        Some(match self.runner.thing(self.object)? {
            Thing::Placeable(p) => match o {
                _ if o == placeable::field::USEABLE.offset => p.useable,
                _ if o == placeable::field::TRAP_FLAG.offset => p.trap_flag,
                _ if o == placeable::field::TRAP_ONE_SHOT.offset => p.trap_one_shot,
                _ if o == placeable::field::FACTION.offset => p.faction,
                _ if o == placeable::field::LOCKED.offset => p.locked,
                _ if o == placeable::field::TRAP_TRIGGER => self.runner.server.state(self.object).map_or(0, |s| s.trap_trigger),
                _ => return None,
            },
            Thing::Door(d) => match o {
                _ if o == door::field::LOCKED.offset => d.locked,
                _ if o == door::field::TRAP_FLAG.offset => d.trap_flag,
                _ if o == door::field::TRAP_ONE_SHOT.offset => d.trap_one_shot,
                _ if o == door::field::FACTION.offset => d.faction,
                _ if o == door::field::LOAD_SCREEN_ID.offset => d.load_screen_id as u32,
                _ if o == door::field::TRAP_TRIGGER => self.runner.server.state(self.object).map_or(0, |s| s.trap_trigger),
                _ => return None,
            },
            Thing::Trigger(t) => match o {
                _ if o == trigger::field::IS_TRANSITION.offset => t.is_transition,
                _ if o == trigger::field::IS_TRAP.offset => t.is_trap,
                _ if o == trigger::field::LOAD_SCREEN_ID.offset => t.load_screen_id as u32,
                _ if o == trap::field::FACTION.offset => t.faction,
                _ if o == trap::field::AUTO_REMOVE_KEY.offset => t.auto_remove_key,
                _ if o == trap::field::ONE_SHOT.offset => t.trap_one_shot,
                _ if o == trap::field::CREATOR.offset => t.creator,
                _ => return None,
            },
            _ => return None,
        })
    }

    fn set_own(&mut self, f: Field, value: u32) {
        let o = f.offset;
        match self.thing_mut() {
            Some(Thing::Placeable(p)) => match o {
                _ if o == placeable::field::USEABLE.offset => p.useable = value,
                _ if o == placeable::field::TRAP_FLAG.offset => p.trap_flag = value,
                _ if o == placeable::field::TRAP_ONE_SHOT.offset => p.trap_one_shot = value,
                _ if o == placeable::field::FACTION.offset => p.faction = value,
                _ if o == placeable::field::LOCKED.offset => p.locked = value,
                _ if o == placeable::field::TRAP_TRIGGER => self.runner.server.state_mut(self.object).trap_trigger = value,
                _ => {}
            },
            Some(Thing::Door(d)) => match o {
                _ if o == door::field::LOCKED.offset => d.locked = value,
                _ if o == door::field::TRAP_FLAG.offset => d.trap_flag = value,
                _ if o == door::field::TRAP_ONE_SHOT.offset => d.trap_one_shot = value,
                _ if o == door::field::FACTION.offset => d.faction = value,
                _ if o == door::field::LOAD_SCREEN_ID.offset => d.load_screen_id = value as u16,
                _ if o == door::field::TRAP_TRIGGER => self.runner.server.state_mut(self.object).trap_trigger = value,
                _ => {}
            },
            Some(Thing::Trigger(t)) => match o {
                _ if o == trigger::field::IS_TRANSITION.offset => t.is_transition = value,
                _ if o == trigger::field::IS_TRAP.offset => t.is_trap = value,
                _ if o == trigger::field::LOAD_SCREEN_ID.offset => t.load_screen_id = value as u16,
                _ if o == trap::field::FACTION.offset => t.faction = value,
                _ if o == trap::field::AUTO_REMOVE_KEY.offset => t.auto_remove_key = value,
                _ if o == trap::field::ONE_SHOT.offset => t.trap_one_shot = value,
                _ if o == trap::field::CREATOR.offset => t.creator = value,
                _ => {}
            },
            _ => {}
        }
    }

    /// The object's string at `offset` (a script slot, the placeable's conversation, a door's or
    /// trigger's link), up to its NUL.
    fn script_text(&self, offset: u16) -> Option<Vec<u8>> {
        let s = &self.runner.server;
        let index = |base: u16, n: usize| (offset >= base && (offset - base).is_multiple_of(8) && (((offset - base) / 8) as usize) < n).then(|| ((offset - base) / 8) as usize);
        let text = |v: &[u8]| v.iter().copied().take_while(|&b| b != 0).collect::<Vec<u8>>();
        match self.kind {
            kind::AREA => s.area_header.scripts.get(index(area::script::slot(0), 4)?).cloned(),
            kind::MODULE => s.module.scripts.get(index(module::script::slot(0), 15)?).cloned(),
            _ => match self.runner.thing(self.object)? {
                Thing::Placeable(p) if offset == object::CONVERSATION => Some(text(&p.conversation)),
                Thing::Placeable(p) => p.scripts.get(index(placeable::script::slot(0), 17)?).cloned(),
                Thing::Door(d) if offset == door::field::LINKED_TO => Some(text(&d.linked_to)),
                Thing::Door(d) if offset == door::field::LINKED_TO_MODULE => Some(text(&d.linked_to_module)),
                Thing::Door(d) if offset == object::CONVERSATION => Some(text(&d.conversation)),
                Thing::Door(d) => d.scripts.get(index(door::script::slot(0), 15)?).cloned(),
                Thing::Trigger(t) if offset == trigger::field::LINKED_TO => Some(text(&t.linked_to)),
                Thing::Trigger(t) if offset == trigger::field::LINKED_TO_MODULE => Some(text(&t.linked_to_module)),
                Thing::Trigger(t) if offset == trap::field::KEY_NAME => Some(text(&t.key_name)),
                Thing::Trigger(t) => t.scripts.get(index(trigger::script::slot(0), 7)?).cloned(),
                Thing::Encounter(e) => e.scripts.get(index(encounter::script::slot(0), 5)?).cloned(),
                Thing::Store(st) if offset == small::store_field::ON_OPEN_STORE => Some(st.on_open_store.clone()),
                Thing::AreaOfEffect(a) => a.scripts.get(index(small::aoe_field::slot(0), 4)?).cloned(),
                _ => None,
            },
        }
    }

    fn set_script(&mut self, offset: u16, text: &[u8]) {
        let k = self.kind;
        let slot = |base: u16| offset.checked_sub(base).map(|d| (d / 8) as usize);
        match self.thing_mut() {
            Some(Thing::Placeable(p)) if k == kind::PLACEABLE => {
                if let Some(s) = slot(placeable::script::slot(0)).and_then(|i| p.scripts.get_mut(i)) {
                    *s = text.to_vec();
                }
            }
            Some(Thing::Door(d)) => {
                if let Some(s) = slot(door::script::slot(0)).and_then(|i| d.scripts.get_mut(i)) {
                    *s = text.to_vec();
                }
            }
            Some(Thing::Trigger(t)) => {
                if let Some(s) = slot(trigger::script::slot(0)).and_then(|i| t.scripts.get_mut(i)) {
                    *s = text.to_vec();
                }
            }
            _ => {}
        }
    }

    fn position(&self, id: u32) -> [f32; 3] {
        self.runner.thing(id).map_or([0.0; 3], |t| t.object().position())
    }

    fn area_field(&self, f: (u16, u8)) -> u32 {
        let area = self.runner.server.area_id();
        self.runner.server.state(area).and_then(|s| s.handler_fields.get(&f).copied()).unwrap_or(0)
    }

    fn set_area_field(&mut self, f: (u16, u8), value: u32) {
        let area = self.runner.server.area_id();
        self.runner.server.state_mut(area).handler_fields.insert(f, value);
    }

    /// A call the simulation has no model of: done as nothing, counted.
    fn not_modelled(&mut self, what: &str) {
        self.runner.not_modelled(&format!("events: {what}"));
    }

    /// The trap trigger's key (KeyName, up to its NUL) as TypeMatch compares it.
    fn trap_key(&self) -> Vec<u8> {
        self.script_text(trap::field::KEY_NAME).unwrap_or_default()
    }

    fn trap_query(&mut self, q: TrapQuery) -> u32 {
        let b = |v: bool| v as u32;
        let has_feat = |r: &Runner, c: u32, feat: u16| r.creature_of(c).is_some_and(|c| c.data.stats.rules.has_feat(feat));
        match q {
            // CFactionManager::GetFaction(the stats' faction) isn't null: within the manager's
            // list (the player's faction 0 and the NPC factions 1..=count; an assumption: the
            // list's length isn't read from the game).
            TrapQuery::HasFaction(c) => {
                let count = self.runner.server.factions.count;
                b(self.runner.creature_of(c).is_some_and(|c| (0..=count).contains(&(c.data.stats.faction as i32))))
            }
            TrapQuery::Reputation { of, toward } => self.runner.reputation(of, toward).unwrap_or(0) as u32,
            // : tsl-rules' effect_immunity without an attacker.
            TrapQuery::Immune(c, immunity) => {
                let immune = crate::combat::with_view(self.runner, self.observer, |v| {
                    use tsl_rules::Creatures as _;
                    let stats = v.creature_stats(ObjectId(c))?;
                    tsl_rules::stats::effect_immunity(v, stats, immunity, None).ok()
                });
                b(immune.flatten().unwrap_or(false))
            }
            TrapQuery::HasFeat(c, feat) => b(has_feat(self.runner, c, feat)),
            // The client party's character 0: the simulation's first client slot.
            TrapQuery::PartyCharacterFeat(feat) => b(self.runner.server.party.client_slots.first().is_some_and(|&c| has_feat(self.runner, c, feat))),
            TrapQuery::KeyInRepository(c) => {
                let key = self.trap_key();
                let w = crate::items::SimItems::new(self.runner);
                tsl_items::acquire::item_repository(&w, c, true).ok().and_then(|repo| find_item_with_tag(&w, repo, &key)).unwrap_or(trap::INVALID)
            }
            TrapQuery::KeyInSlot(c, slot) => {
                let key = self.trap_key();
                let w = crate::items::SimItems::new(self.runner);
                let id = w.slot_id(c, slot as usize).unwrap_or(INVALID);
                b(id != INVALID && crate::host::find_item(&w.runner.server, id).is_some_and(|i| text_eq(&i.object.tag, &key)))
            }
            TrapQuery::SlotItem(c, slot) => crate::items::SimItems::new(self.runner).slot_id(c, slot as usize).unwrap_or(INVALID),
        }
    }

    /// calls on the key it found (handlers/trap.rs).
    fn trap_call(&mut self, c: TrapCall) {
        let mut w = crate::items::SimItems::new(self.runner);
        let mut left = false;
        match c {
            TrapCall::RemoveKey { creature, item } => {
                let removed = tsl_items::acquire::item_repository(&w, creature, true).and_then(|repo| tsl_items::acquire::remove_from_repository(&mut w, repo, item));
                left = removed.is_err();
            }
            // : the first of the 20 slots holding it emptied.
            TrapCall::ClearSlot { creature, item } => {
                if let Some(index) = (0..20).find(|&i| w.slot_id(creature, i) == Ok(item)) {
                    w.set_slot_id(creature, index, INVALID);
                }
            }
            TrapCall::DeleteItem(item) => w.delete_item(item),
        }
        if left {
            self.not_modelled("CItemRepository::RemoveItem left");
        }
    }

    /// A transition's module move:
    /// the flag MainLoop reads at the end of this frame's UpdateState (module_change.rs carries
    /// it out). The handlers only get here with a LinkedToModule (their strlen test).
    fn move_to(&mut self, linked_to: Vec<u8>, module: Vec<u8>) {
        if let Some(d) = crate::transition::Destination::of(&linked_to, &module) {
            let p = &mut self.runner.server.presentation;
            p.move_to_module = 1;
            p.module = d.module.clone();
            p.waypoint = String::from_utf8_lossy(&d.tag).into_owned();
            let me = self.object;
            crate::module_change::note(self.runner, format!("the transition {me:#x}'s second event: 1, module {:?}, waypoint {:?}", d.module, String::from_utf8_lossy(&d.tag)));
        }
    }
}

/// CSWSArea's transition fields.
const PENDING: (u16, u8) = (0x2f8, 4);
const LAST_ID: (u16, u8) = (0x2fc, 1);
const PENDING_ID: (u16, u8) = (0x2fd, 1);

impl Host for SimHandler<'_> {
    fn id(&self) -> u32 {
        self.object
    }

    fn get(&mut self, f: Field) -> u32 {
        let id = self.object;
        let st = self.runner.server.state(id);
        // The module keeps its records on the module (server.rs's Module), the others on their
        // states.
        let records = if self.kind == kind::MODULE { self.runner.server.module.records } else { st.map(|s| s.records).unwrap_or_default() };
        match self.slot(f) {
            Slot::UserEvent => st.map_or(0, |s| s.user_event as u32),
            Slot::Entering => records.entering,
            Slot::Exiting => records.exiting,
            Slot::ItemAcquired => records.item_acquired,
            Slot::ItemAcquiredFrom => records.item_acquired_from,
            Slot::ItemLost => records.item_lost,
            Slot::ItemLostBy => records.item_lost_by,
            Slot::UsedBy => records.used_by,
            Slot::Opener => match self.runner.thing(id) {
                Some(Thing::Store(s)) => s.last_opener.0,
                _ => INVALID,
            },
            Slot::Destroyable => st.map_or(1, |s| s.destroyable.0 as u32),
            Slot::Own => self.own(f).unwrap_or(0),
            Slot::Speaker => self.runner.server.dialogue.objects.get(&id).map_or(0, |o| o.last_speaker),
            Slot::ListenNumber => self.runner.server.dialogue.objects.get(&id).map_or(0, |o| o.listen_number as u32),
            Slot::DialogArgument => self.runner.server.dialogue.objects.get(&id).map_or(0, |o| o.dialog_arg),
            Slot::Other => st.and_then(|s| s.handler_fields.get(&(f.offset, f.width)).copied()).unwrap_or(0),
        }
    }

    fn set(&mut self, f: Field, value: u32) {
        let value = match f.width {
            1 => value & 0xff,
            2 => value & 0xffff,
            _ => value,
        };
        let id = self.object;
        let slot = self.slot(f);
        match slot {
            Slot::Opener => {
                if let Some(Thing::Store(s)) = self.thing_mut() {
                    s.last_opener = ObjectId(value);
                }
                return;
            }
            Slot::Own => return self.set_own(f, value),
            Slot::Speaker => return self.runner.server.dialogue.object_mut(id).last_speaker = value,
            Slot::ListenNumber => return self.runner.server.dialogue.object_mut(id).listen_number = value as i32,
            Slot::DialogArgument => return self.runner.server.dialogue.object_mut(id).dialog_arg = value,
            // The melee attack's type and mode come from a record the simulation doesn't keep.
            Slot::Other if !self.record_known && (f == object::LAST_ATTACK_TYPE || f == object::LAST_ATTACK_MODE) => return,
            _ => {}
        }
        let module = self.kind == kind::MODULE;
        let s = &mut self.runner.server;
        let records = if module { &mut s.module.records } else { &mut s.state_mut(id).records };
        match slot {
            Slot::Entering => records.entering = value,
            Slot::Exiting => records.exiting = value,
            Slot::ItemAcquired => records.item_acquired = value,
            Slot::ItemAcquiredFrom => records.item_acquired_from = value,
            Slot::ItemLost => records.item_lost = value,
            Slot::ItemLostBy => records.item_lost_by = value,
            Slot::UsedBy => records.used_by = value,
            Slot::UserEvent => s.state_mut(id).user_event = value as i32,
            Slot::Destroyable => s.state_mut(id).destroyable.0 = value as i32,
            _ => {
                s.state_mut(id).handler_fields.insert((f.offset, f.width), value);
            }
        }
    }

    fn text(&mut self, offset: u16) -> Vec<u8> {
        self.script_text(offset).unwrap_or_default()
    }

    fn ask(&mut self, q: Query) -> u32 {
        let r = &*self.runner;
        let b = |v: bool| v as u32;
        let creature = |c: u32| r.creature_of(c).map(|c| &c.data);
        match q {
            Query::IsCreature(c) | Query::GameObjectIsCreature(c) => b(r.creature_of(c).is_some()),
            Query::IsItem(c) => b(r.object_kind(c) == Some(kind::ITEM)),
            Query::IsPlaceable(c) => b(r.object_kind(c) == Some(kind::PLACEABLE)),
            Query::ObjectType(c) => r.object_kind(c).unwrap_or(0) as u32,
            Query::LookupType(c) => r.object_kind(c).map_or(NO_OBJECT, u32::from),
            // A spell's target of a type above the area's, in the handler's object's area.
            Query::InSameArea(c) => {
                let area = |id: u32| r.thing(id).map(|t| t.object().area);
                b(r.object_kind(c).is_some_and(|k| k > tsl_events::update::AREA_TYPE) && area(c).is_some() && area(c) == area(self.object))
            }
            Query::Position(c, i) => self.position(c).get(i as usize).map_or(0, |v| v.to_bits()),
            Query::OwnPosition(i) => self.position(self.object).get(i as usize).map_or(0, |v| v.to_bits()),
            Query::LoadFromSaveGame => b(r.server.load_from_save),
            Query::PartyMember(c) => b(r.party_member(c)),
            Query::InArea => b(r.thing(self.object).is_some()),
            // GuiBusy reflects active/starting conversations (`gui_state != 0`), preventing area
            // transitions from firing mid-dialogue or mid-cutscene.
            Query::IsPlayer(_) | Query::AttackDebug => 0,
            Query::GuiBusy => b(r.server.dialogue.gui_state != 0),
            Query::TransitionPending => self.area_field(PENDING),
            Query::TransitionId => self.area_field(PENDING_ID),
            Query::CreatureIsPc(c) => b(creature(c).is_some_and(|c| c.stats.is_pc != 0)),
            Query::PartyLeader(c) => b(c != INVALID && r.server.party.leader_creature() == c),
            // CSWParty::IsPartyTogether: the player and every party member at 1 hit point or more.
            Query::PartyTogether => b(r.server.party.creatures.iter().all(|&c| r.creature_of(c).is_none() || hit_points(r, c) >= 1)),
            Query::Dead(c) => b(dead(r, c)),
            Query::OwnDead => b(dead(r, self.object)),
            Query::HitPoints(c) => hit_points(r, c) as u16 as u32,
            Query::OwnHitPoints => hit_points(r, self.object) as u16 as u32,
            Query::Faction(c) => creature(c).map_or(0, |c| c.stats.faction),
            Query::Reputation(c) => r.reputation(self.object, c).unwrap_or(0) as u32,
            // Effective GetSkillRank (base + ability mod + item/feat/effect modifiers, R2-50),
            // falling back to base skill ranks when rule tables aren't loaded.
            Query::SkillRank(c, skill) => {
                let effective = creature(c).and_then(|cr| {
                    let tables = r.server.rules.rule_tables.as_ref()?;
                    let view = tsl_world::rules_view::RulesView::new(tables, vec![cr], crate::creature_stats::rules_server(r));
                    tsl_rules::stats::skill_rank(&view, ObjectId(c), skill as u8, None, false).ok()
                });
                let rank = effective.unwrap_or_else(|| creature(c).map_or(0, |cr| cr.stats.rules.skill_ranks.get(skill as usize).copied().unwrap_or(0) as u8));
                u32::from(rank)
            }
            // which the door's and placeable's lifts call a feat: an effect
            // immunity (the trap's type; tsl-rules effect_immunity), as the trap trigger asks it.
            Query::Feat(c, immunity) => self.trap_query(TrapQuery::Immune(c, immunity)),
            Query::ItemInSlot(c, slot) => creature(c).and_then(|c| c.equipment.iter().find(|(s, _)| *s == slot).map(|(_, i)| i.object.id.0)).unwrap_or(INVALID),
            // / : the lock's DC (lock.rs), with the client options' difficulty adjustment (-5, 0, +5).
            Query::DisarmDc => r.lock_of(self.object).map_or(0, |l| crate::lock::unlock_dc(&l, tsl_actions::mines::difficulty_mod(tsl_world::rules::Rules::difficulty(&r.server.rules))) as u32),
            Query::IsLinked => b(matches!(r.thing(self.object), Some(Thing::Door(d)) if matches!(d.linked_to_flags, 1 | 2))),
            // An action of this type in the object's queue whose object is this one.
            Query::HasAction(t, v) => b(r.server.state(self.object).is_some_and(|s| s.actions.nodes.iter().any(|n| n.kind == t && n.count() > 0 && n.object(0) == v))),
            // The trap trigger mines.rs keeps for a placeable.
            Query::TrapTriggerType(_) => match r.server.state(self.object).map(|s| s.trap_trigger).and_then(|t| r.thing(t)) {
                Some(Thing::Trigger(t)) => t.trap_type as u32,
                _ => 0,
            },
            Query::Trap(q) => self.trap_query(q),
            // Not modelled for these handlers: an answer of none.
            _ => 0,
        }
    }

    fn call(&mut self, c: Call) -> u32 {
        let me = self.object;
        match c {
            Call::RunScript { script, object } => {
                let name = match script {
                    Script::Slot(offset) => self.script_text(offset).unwrap_or_default(),
                    Script::Named(name) => name.as_bytes().to_vec(),
                    Script::Data => match &self.carried {
                        Carried::Impact(i) => i.script.clone(),
                        _ => Vec::new(),
                    },
                };
                // A container's own scripts (CSWSPlaceable::EventHandler : OnOpen for 0x16, OnClosed for
                // 0x17, OnInvDisturbed for 0x1b) say in the viewer's log that they ran, and with which script.
                if let Script::Slot(offset) = script
                    && self.kind == kind::PLACEABLE
                    && let Some(slot) = [(placeable::script::ON_OPEN, "OnOpen"), (placeable::script::ON_CLOSED, "OnClosed"), (placeable::script::ON_INV_DISTURBED, "OnInvDisturbed")]
                        .iter()
                        .find(|(o, _)| *o == offset)
                        .map(|(_, s)| *s)
                {
                    let tag = crate::dialogue::tag_of(self.runner, me).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
                    let shown = if name.is_empty() { "no script".to_string() } else { String::from_utf8_lossy(&name).into_owned() };
                    crate::items::container_log(self.runner, format!("{me:#x} ({tag}): its {slot} runs ({shown}) for {object:#x}"));
                }
                if !name.is_empty() {
                    // The action and combat deliveries' scripts (a door's OnClosed, OnMeleeAttacked)
                    // wait for a replay's recorded run, as they did before the lifts ran them.
                    if matches!(self.event, ai::CLOSE_OBJECT | ai::ON_MELEE_ATTACKED) {
                        self.runner.action_script(&name, object, self.observer);
                    } else {
                        self.runner.run_script(&name, object, self.observer);
                    }
                }
            }
            Call::RunSituation { object } => {
                if let Carried::Situation(s) = &self.carried {
                    let s = s.clone();
                    self.runner.run_situation(&s, object, self.observer);
                }
            }
            Call::SetScript { slot, text } => self.set_script(slot, text.as_bytes()),
            Call::SetLoadFromSaveGame(v) => self.runner.server.load_from_save = v != 0,
            Call::SetLastHostileActor(a) => {
                self.runner.server.state_mut(me).handler_fields.insert((object::LAST_HOSTILE_ACTOR.offset, 4), a);
            }
            Call::DeleteGameObject(id) => self.runner.destroy(id),
            Call::EncounterEntered(creature) => self.runner.encounter_entered(me, creature, self.observer),
            Call::EncounterExited => self.runner.encounter_exited(me, self.observer),
            Call::AddEvent { days, ms, caller, object, kind, event } => {
                if self.kind == kind::TRIGGER && object == me && kind == tsl_events::kind::DESTROY_OBJECT {
                    self.runner.server.state_mut(me).trap_spent = true;
                }
                let data = match event {
                    Some(e) => Data::Script(e.image()),
                    None => Data::None,
                };
                let s = &mut self.runner.server;
                s.events.add_delta(&s.clock, days, ms, caller, object, kind, data);
            }
            // The object leaves the area with its deletion (`destroy`).
            Call::RemoveFromArea => {
                if self.kind == kind::AREA_OF_EFFECT {
                    self.runner.aoe_remove_from_area(me, self.observer);
                }
            }
            Call::SetFadeOutTime(mode) if self.kind == kind::TRIGGER => {
                crate::client_update::set_fade(self.runner, me, tsl_objects::object::Fade::Out, mode);
            }
            Call::Delete => {
                if self.kind == kind::TRIGGER
                    && let Some(Thing::Trigger(tr)) = self.runner.thing(me)
                    && tr.is_trap != 0
                {
                    let mode = self.runner.server.state(me).map_or(0, |s| s.fade[2]);
                    if mode == 1 || mode == 2 {
                        let (trap_type, position) = (tr.trap_type, tr.object.position());
                        crate::presentation::trap_trigger_deleted(
                            self.runner,
                            crate::presentation::TrapTriggerDeleted { trigger: me, mode, trap_type, position },
                        );
                    }
                }
                self.runner.destroy(me);
            }
            // A linked door's destroy keeps the object (left in state 3) and takes its box.
            Call::RemoveStaticBoundingBox => {
                if let Some(area) = self.runner.server.area.as_mut() {
                    area.remove_static_box(ObjectId(me));
                }
            }
            // --- doors ---
            Call::OpenDoor(opener) => self.runner.door_event(me, opener, true, self.observer),
            Call::SetOpenState(state) => {
                self.runner.set_door_state(me, state as u8);
            }
            Call::CloseLinkedDoor => self.runner.close_linked_door(me),
            // --- effects (tsl-rules: creatures only) ---
            Call::ApplyEffect { .. } => {
                if let Carried::Effect(e) = &self.carried {
                    let e = (**e).clone();
                    crate::combat::apply_effect_event(self.runner, INVALID, me, e, self.observer);
                }
            }
            Call::RemoveEffectById(..) => {
                if let Carried::Effect(e) = &self.carried {
                    let e = (**e).clone();
                    crate::script_misc::remove_effect_event(self.runner, me, e, self.observer);
                }
            }
            Call::SetAnimation(v) => {
                if let Some(t) = self.thing_mut() {
                    t.object_mut().animation = v;
                }
            }
            // The placeable's SetEffectSpellId writes its.
            Call::SetEffectSpellId(v) => {
                self.runner.server.state_mut(me).handler_fields.insert((placeable::field::EFFECT_SPELL.offset, 4), v);
            }
            // --- a caster or attacker ---
            Call::CombatTarget { creature, target } => crate::combat::combat_state_versus(self.runner, creature, target, self.observer),
            Call::CombatMode { creature, mode } => self.runner.excite(creature, mode as u8),
            Call::SetLastWeapon { creature, item } => {
                if self.runner.creature_of(creature).is_some() {
                    crate::combat::set_field(self.runner, creature, tsl_combat::CreatureField(0x194, 4), item);
                }
            }
            // --- the conversation (dialogue.rs) ---
            Call::SetConversation(text) => {
                let o = self.runner.server.dialogue.object_mut(me);
                o.conversation_resref = text;
                o.listen_unknown = false;
            }
            Call::SetLastConversation(text) => self.runner.server.dialogue.last_conversation = text,
            Call::SetActionConversation(v) => self.runner.server.dialogue.action_conversation = v != 0,
            Call::ClearMatchedExpressionStrings => self.runner.server.dialogue.object_mut(me).matched.clear(),
            Call::AddMatchedExpressionString(text) => self.runner.server.dialogue.object_mut(me).matched.push(text),
            // --- transitions ---
            Call::NextTransitionId => {
                // CSWSArea::GetNextTransitionPendingID: the next id, never 0.
                let mut id = (self.area_field(LAST_ID) as u8).wrapping_add(1);
                if id == 0 {
                    id = 1;
                }
                self.set_area_field(LAST_ID, id as u32);
                return id as u32;
            }
            Call::SetTransitionPending { pending, id } => {
                self.set_area_field(PENDING, pending);
                self.set_area_field(PENDING_ID, id as u32);
                self.runner.server.area_header.trans_pending = pending;
                if let Some(area) = self.runner.server.area.as_mut() {
                    area.header.trans_pending = pending;
                }
            }
            Call::MoveToModule { module, waypoint } => {
                let (module, waypoint) = (self.text(module), self.text(waypoint));
                self.move_to(waypoint, module);
            }
            Call::TransitionMove(strings) => {
                let at = |i: usize| strings.get(i).cloned().unwrap_or_default();
                self.move_to(at(1), at(0));
            }
            // --- traps (mines.rs keeps a door's or placeable's trap trigger) ---
            // The object off the area's list of mines: GetArea, CExoArrayList::Count(id), and when the id
            // is there CExoArrayList<int>::remove(id) (the first match).
            Call::RemoveFromTrapList => {
                if self.runner.thing(me).is_some()
                    && let Some(list) = self.runner.area_mines_mut()
                    && let Some(at) = list.iter().position(|&x| x == me)
                {
                    list.remove(at);
                }
            }
            Call::DeleteTrapTrigger(_) => {
                let t = self.runner.server.state(me).map_or(0, |s| s.trap_trigger);
                let trap = match self.runner.thing(t) {
                    Some(Thing::Trigger(tr)) if t != 0 => Some((tr.trap_type, tr.object.position())),
                    _ => None,
                };
                match trap {
                    Some((trap_type, position)) => {
                        crate::client_update::set_fade(self.runner, t, tsl_objects::object::Fade::Out, 1);
                        crate::presentation::trap_trigger_deleted(self.runner, crate::presentation::TrapTriggerDeleted { trigger: t, mode: 1, trap_type, position });
                        let line = format!("trap trigger {t:#x} (traps.2da row {trap_type}) of {me:#x} deleted: SetFadeOutTime(1), RemoveFromArea, delete");
                        crate::presentation::traps_log(self.runner, line);
                        self.runner.destroy(t);
                    }
                    None => {
                        let line = format!("{me:#x}'s DeleteTrapTrigger: no trap trigger there ({t:#x}), nothing deleted (the handler's null test)");
                        crate::presentation::traps_log(self.runner, line);
                    }
                }
            }
            // The area's SPAWN_BODY_BAG: the bag placed in the area (create::bag_arrives). The
            // collision box isn't asked for: PlaceableMesh answers 0 here (no collision meshes).
            Call::AddPlaceableToArea { placeable, position } => crate::create::bag_arrives(self.runner, me, placeable, position),
            // --- placeables ---
            Call::ClosePlaceable => {
                if self.runner.server.open_containers.contains(&me) {
                    let opener = self.runner.server.party.controlled_creature();
                    crate::items::close_container(self.runner, me, opener, false);
                }
            }
            Call::SpawnBodyBag => {
                crate::create::body_bag(self.runner, me);
            }
            Call::AcquireItem(item) => {
                let mut w = crate::items::SimItems::new(self.runner);
                w.pin_possessor(item);
                let mut held = Some(item);
                if tsl_items::acquire::placeable_acquire_item(&mut w, me, &mut held, INVALID, 1).is_err() {
                    self.not_modelled("CSWSPlaceable::AcquireItem left");
                }
            }
            // CSWSCreature::SendFeedbackMessage(message, null) to a party member (the trap's 0x52 from a door's or trigger's
            // handler: a fixed GUI string): kept for the viewer's AddFeedbackMessage (party.calls, as the experience's is).
            Call::Feedback { creature, message, data: handlers::Message::None } if self.runner.party_member(creature) => {
                self.runner.server.party.calls.push(crate::party_world::Call::Feedback { creature, message, integer: None });
            }
            // CSWSCreature::SendFeedbackMessage(0xd, data with this door's id) (CSWSDoor::EventHandler, the OnFailToOpen
            // event 0x22: a locked door nobody has a queued open for): sent only to a creature with a client object (the
            // player's), kept for the viewer's AddFeedbackMessage (ObjectFeedback, as a locked placeable's from the
            // use action is, interact.rs): case 0xd plays the door's locked sound and sets its feedback info ("Locked").
            Call::Feedback { creature, message, data: handlers::Message::Objects(objects) }
                if creature == self.runner.server.party.controlled_creature() || creature == crate::dialogue::player_creature(self.runner) =>
            {
                self.runner.server.party.calls.push(crate::party_world::Call::ObjectFeedback { creature, message, object: objects.first().copied() });
            }
            // A mine's blast attempt on this door: the line the client appends to its message buffer, kept for the viewer
            // (party.calls, as the kill's message is).
            Call::DisarmMessage { success, total, rank, roll, dc } => {
                self.runner.server.party.calls.push(crate::party_world::Call::BlastMessage { success, total, rank, roll, dc });
            }
            // --- a trap trigger set off ---
            Call::TrapEntered { integer } => {
                if !self.runner.server.state(me).is_some_and(|s| s.trap_spent) {
                    trap::trap_entered(self, integer);
                }
            }
            Call::Trap(c) => self.trap_call(c),
            // The data freed: the game's memory.
            Call::FreeScriptEvent | Call::FreeMessage | Call::FreeData => {}
            // The client's (the fades, the pause, the loading screen, messages and notes), and what
            // the simulation has no model of.
            other => {
                let name = format!("{other:?}");
                let name = name.split([' ', '(', '{']).next().unwrap_or("").to_string();
                let handler = match self.kind {
                    kind::DOOR => "CSWSDoor",
                    kind::TRIGGER => "CSWSTrigger",
                    kind::PLACEABLE => "CSWSPlaceable",
                    kind::AREA => "the area",
                    kind::MODULE => "the module",
                    kind::ENCOUNTER => "CSWSEncounter",
                    kind::STORE => "CSWSStore",
                    kind::AREA_OF_EFFECT => "CSWSAreaOfEffectObject",
                    _ => "a handler",
                };
                self.not_modelled(&format!("{handler}'s {name}"));
            }
        }
        0
    }
}

/// CItemRepository::FindItemWithTag(tag): the first item of the repository whose tag
/// TypeMatches `tag`, a bag's items searched right after the bag (when the bag itself doesn't
/// match); None for none (the game's OBJECT_INVALID). None too where tsl-items leaves a step.
fn find_item_with_tag(w: &crate::items::SimItems, repo: <crate::items::SimItems as tsl_items::World>::Repo, tag: &[u8]) -> Option<u32> {
    for id in w.repo_ids(repo).ok()? {
        let Some(item) = crate::host::find_item(&w.runner.server, id) else { continue };
        if text_eq(&item.object.tag, tag) {
            return Some(id);
        }
        if let Ok(Some(bag)) = w.bag_repo(id)
            && let Some(found) = find_item_with_tag(w, bag, tag)
        {
            return Some(found);
        }
    }
    None
}

/// TypeMatch, CExoString's equality: the texts up to their NULs, a null string equal
/// to an empty one.
fn text_eq(a: &[u8], b: &[u8]) -> bool {
    let cut = |v: &[u8]| v.iter().position(|&c| c == 0).unwrap_or(v.len());
    a[..cut(a)] == b[..cut(b)]
}

/// CSWSItem's handler's view of the simulation: tsl-items' World over the Runner (`SimItems`,
/// one for the whole run, so an item taken out of a repository stays held until it is deleted).
struct SimItem<'a> {
    items: crate::items::SimItems<'a>,
    observer: &'a mut dyn Observer,
    id: u32,
    carried: Carried,
    /// The creature RemoveItem was called on (the notice's).
    creature: u32,
    /// A tsl-items step left (`Left`): the item goes as before the lift ran (`destroy`).
    failed: bool,
}

impl SimItem<'_> {
    fn runner(&self) -> &Runner {
        self.items.runner
    }

    fn left<T>(&mut self, r: tsl_items::Answer<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(_) => {
                self.failed = true;
                None
            }
        }
    }
}

impl Host for SimItem<'_> {
    fn id(&self) -> u32 {
        self.id
    }

    fn get(&mut self, f: Field) -> u32 {
        let id = self.id;
        if f == item_handler::field::POSSESSOR {
            self.items.item_possessor(id)
        } else if f == item_handler::field::STACK_SIZE {
            crate::host::find_item(&self.runner().server, id).map_or(0, |i| i.stack_size)
        } else if f == object::DESTROYABLE {
            self.runner().server.state(id).map_or(1, |s| s.destroyable.0 as u32)
        } else {
            self.runner().server.state(id).and_then(|s| s.handler_fields.get(&(f.offset, f.width)).copied()).unwrap_or(0)
        }
    }

    fn set(&mut self, f: Field, value: u32) {
        let id = self.id;
        if f == item_handler::field::STACK_SIZE {
            self.items.runner.set_stack_size(id, value);
        } else {
            self.items.runner.server.state_mut(id).handler_fields.insert((f.offset, f.width), value);
        }
    }

    fn text(&mut self, _offset: u16) -> Vec<u8> {
        Vec::new()
    }

    fn ask(&mut self, q: Query) -> u32 {
        let b = |v: bool| v as u32;
        let id = self.id;
        match q {
            Query::IsCreature(c) => b(self.runner().creature_of(c).is_some()),
            Query::LookupType(c) => self.runner().object_kind(c).map_or(NO_OBJECT, u32::from),
            Query::PartyMember(c) => b(self.items.is_party_member(c)),
            Query::Item(ItemQuery::Worn(c)) => {
                let worn = self.items.item_equipped(c, id);
                b(self.left(worn).unwrap_or(false))
            }
            Query::Item(ItemQuery::BaseWeight) => {
                let base = self.items.item_base(id);
                let base = self.left(base).unwrap_or(0);
                tsl_world::rules::int_value(&self.runner().server.rules, tsl_world::rules::Table::BaseItems, base as i32, "TenthLBS").unwrap_or(0) as u8 as u32
            }
            Query::Item(ItemQuery::WornWeight(c)) => self.items.worn_weight(c) as u32,
            Query::Item(ItemQuery::InRepository(holder, at)) => {
                let repo = if at == item_handler::repository::BAG { self.items.bag_repo(holder) } else { self.items.placeable_repo(holder).map(Some) };
                let held = repo.and_then(|r| match r {
                    Some(r) => self.items.repo_ids(r).map(|ids| ids.contains(&id)),
                    None => Ok(false),
                });
                b(self.left(held).unwrap_or(false))
            }
            Query::Item(ItemQuery::PlaceableInventory(p)) => b(self.items.placeable_has_inventory(p)),
            Query::Item(ItemQuery::StoreHolds(s)) => {
                let holds = tsl_items::store::store_holds_item(&self.items, s, id);
                b(self.left(holds).unwrap_or(false))
            }
            _ => 0,
        }
    }

    fn call(&mut self, c: Call) -> u32 {
        let id = self.id;
        match c {
            Call::RunSituation { object } => {
                if let Carried::Situation(s) = &self.carried {
                    let s = s.clone();
                    self.items.runner.run_situation(&s, object, self.observer);
                }
            }
            Call::AddEvent { days, ms, caller, object, kind, event } => {
                let data = match event {
                    Some(e) => Data::Script(e.image()),
                    None => Data::None,
                };
                let s = &mut self.items.runner.server;
                s.events.add_delta(&s.clock, days, ms, caller, object, kind, data);
            }
            Call::Item(ItemCall::SetWornWeight { creature, weight }) => self.items.set_worn_weight(creature, weight as i32),
            // No player has a container's inventory open in the simulation.
            Call::Item(ItemCall::CloseContainer) => {}
            Call::Item(ItemCall::CreatureRemoveItem(creature)) => {
                self.creature = creature;
                let r = tsl_items::acquire::creature_remove_item(&mut self.items, creature, id, 0, 1);
                self.left(r);
            }
            Call::Item(ItemCall::TakenNotice) => {
                let creature = self.creature;
                self.items.notify_removed(creature);
            }
            Call::Item(ItemCall::RemoveFromRepository(holder, at)) => {
                let repo = if at == item_handler::repository::BAG { self.items.bag_repo(holder) } else { self.items.placeable_repo(holder).map(Some) };
                let r = match repo {
                    Ok(Some(repo)) => tsl_items::acquire::remove_from_repository(&mut self.items, repo, id).map(|_| ()),
                    Ok(None) => Ok(()),
                    Err(e) => Err(e),
                };
                self.left(r);
            }
            Call::Item(ItemCall::StoreRemoveItem(store)) => {
                let r = tsl_items::store::store_remove_item(&mut self.items, store, id);
                self.left(r);
            }
            Call::Item(ItemCall::ReleasePossessor) => {
                let r = tsl_items::acquire::set_possessor(&mut self.items, id, INVALID, 1, 1, INVALID);
                self.left(r);
            }
            // CSWSItem::RemoveFromArea: a floor item leaves the area (SimItems).
            Call::RemoveFromArea => self.items.remove_from_area(id),
            Call::Delete => {
                self.items.delete_item(id);
                // A step tsl-items left: gone from the area, the AI lists and the tag table too.
                if self.failed {
                    self.items.runner.destroy(id);
                }
            }
            _ => {}
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_but_the_creature_s_is_implemented() {
        for k in [kind::PLACEABLE, kind::AREA, kind::MODULE, kind::ENCOUNTER, kind::STORE, kind::AREA_OF_EFFECT, kind::DOOR, kind::TRIGGER, kind::ITEM, kind::WAYPOINT, kind::SOUND] {
            assert!(is_handled_event(k));
        }
        assert!(!is_handled_event(kind::CREATURE));
    }

    #[test]
    fn the_area_s_transition_fields_are_the_lift_s() {
        assert_eq!(PENDING, (area::field::TRANSITION_PENDING.offset, area::field::TRANSITION_PENDING.width));
        assert_eq!(PENDING_ID, (area::field::TRANSITION_ID.offset, area::field::TRANSITION_ID.width));
    }

    #[test]
    fn one_shot_trap_trigger_fires_only_once_for_simultaneous_party_entries() {
        use crate::area::{Area, Creature as SimCreature, Thing};
        use crate::events::{Data, ScriptEvent};
        use crate::script::Runner;
        use tsl_world::creature::Creature;
        use tsl_world::trigger::Trigger;

        let mut r = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let mut t = Trigger::new(ObjectId(100));
        t.is_trap = 1;
        t.trap_one_shot = 1;
        t.faction = 1; // hostile
        t.creator = INVALID;
        t.scripts[4] = b"k_trp_generic".to_vec();
        area.objects.insert(ObjectId(100), Thing::Trigger(Box::new(t)));
        area.add_to_list(ObjectId(100));
        for cid in [200u32, 201u32] {
            let mut c = Creature::new(ObjectId(cid));
            c.stats.faction = 2; // player party faction
            c.object.set_current_hp(50);
            c.object.max_hp = 50;
            area.objects.insert(ObjectId(cid), Thing::Creature(Box::new(SimCreature { data: c, pathfind: tsl_walkmesh::Walker::new(cid, 0.4, 0.4, 1.8) })));
            area.add_to_list(ObjectId(cid));
        }
        r.server.area = Some(area);
        r.server.party.creatures = vec![200, 201];
        r.server.party.client_slots = vec![200, 201];

        let mut obs = crate::script::Quiet;
        // Queue TWO ENTERED events (integer=1 bypasses faction table lookup so trap sets off cleanly)
        // on the same one-shot mine before DESTROY_OBJECT runs.
        for cid in [200u32, 201u32] {
            let ev = crate::events::Event {
                day: 0,
                time: 0,
                caller: cid,
                object: 100,
                kind: ai::SIGNAL_EVENT,
                data: Data::Script(ScriptEvent { kind: crate::events::script_event::ENTERED, objects: vec![cid], integers: vec![1], floats: Vec::new(), strings: Vec::new() }),
            };
            deliver(&mut r, ev, kind::TRIGGER, &mut obs);
        }
        assert!(r.server.state(100).is_some_and(|s| s.trap_spent));
        assert_eq!(
            r.server.events.events.iter().filter(|e| e.object == 100 && e.kind == tsl_events::kind::DESTROY_OBJECT).count(),
            1,
            "one-shot mine must detonate and queue DESTROY_OBJECT only ONCE for simultaneous party entries"
        );
        // Second entry must not have emitted a second SET_OFF_FEEDBACK (0x52) or queued another destroy.
        let feedbacks = r.server.party.calls.iter().filter(|c| matches!(c, crate::party_world::Call::Feedback { message, .. } if *message == trap::SET_OFF_FEEDBACK)).count();
        assert_eq!(feedbacks, 1, "mine trigger feedback must fire only once (got {feedbacks})");
    }
}
