//! The standalone event handlers in the simulation's frame (event_handlers.rs) on the 201TEL test
//! save (needs the install and the save; skipped without them): script events queued to a
//! placeable, a store, the area and the module and delivered by the frame's UpdateState land in
//! the records the scripts read back (GetLastUsedBy, GetLastOpenedBy, GetUserDefinedEventNumber
//! GetEnteringObject, the module's item records), as tsl-events' lifts write them.

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::events::{Data, ScriptEvent, kind};
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 201TEL test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn call(r: &mut Runner, name: &str, args: &[Value], me: u32) -> Vec<Value> {
    match r.engine_call(name, args, me) {
        Answer::Push(values) => values,
        other => panic!("{name}: {other:?}"),
    }
}

/// A script event to `object` from `caller`, due now, then a frame.
fn deliver(r: &mut Runner, lenient: &mut Lenient, caller: u32, object: u32, e: ScriptEvent) {
    let s = &mut r.server;
    assert!(s.events.add_delta(&s.clock, 0, 0, caller, object, kind::SIGNAL_EVENT, Data::Script(e)));
    r.frame(33_333, lenient);
}

fn find(r: &Runner, pick: impl Fn(&Thing) -> bool) -> Option<u32> {
    r.server.area.as_ref()?.things().find(|t| pick(t)).map(|t| t.object().id.0)
}

#[test]
fn script_events_reach_the_lifted_handlers_records() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures.first().copied().expect("the player");
    let module = r.server.module.id;
    let area = r.server.area_id();

    // The module's acquire event (0x13): object 0 the item, object 1 where it came from.
    deliver(&mut r, &mut lenient, pc, module, ScriptEvent { kind: 0x13, objects: vec![0x1234, pc], ..ScriptEvent::default() });
    assert_eq!(call(&mut r, "GetModuleItemAcquired", &[], 0), [Value::Object(0x1234)]);
    assert_eq!(call(&mut r, "GetModuleItemAcquiredFrom", &[], 0), [Value::Object(pc)]);

    // The area's user-defined event (0xb): its number.
    deliver(&mut r, &mut lenient, pc, area, ScriptEvent { kind: 0xb, integers: vec![4242], ..ScriptEvent::default() });
    assert_eq!(r.server.state(area).map(|s| s.user_event), Some(4242));

    // A useable placeable used (0x19): GetLastUsedBy; one that isn't useable keeps its record.
    {
        let p = find(&r, |t| matches!(t, Thing::Placeable(p) if p.useable != 0)).expect("a useable placeable");
        deliver(&mut r, &mut lenient, pc, p, ScriptEvent::new(0x19));
        assert_eq!(r.server.state(p).map(|s| s.records.used_by), Some(pc));
        // Disturbed (0x1b): the caller, the type and the item, in the handler's own fields.
        deliver(&mut r, &mut lenient, pc, p, ScriptEvent { kind: 0x1b, integers: vec![2], objects: vec![0x99], ..ScriptEvent::default() });
        let f = |o: u16| r.server.state(p).and_then(|s| s.handler_fields.get(&(o, 4)).copied());
        assert_eq!((f(0x188), f(0x19c), f(0x198)), (Some(pc), Some(2), Some(0x99)));
    }
    if let Some(p) = find(&r, |t| matches!(t, Thing::Placeable(p) if p.useable == 0)) {
        deliver(&mut r, &mut lenient, pc, p, ScriptEvent::new(0x19));
        assert_ne!(r.server.state(p).map(|s| s.records.used_by), Some(pc));
    }

    // A store opened (0x16): its opener (201TEL's area loads none: the shops' stores come later).
    if let Some(st) = find(&r, |t| matches!(t, Thing::Store(_))) {
        deliver(&mut r, &mut lenient, pc, st, ScriptEvent::new(0x16));
        let opener = match r.thing(st) {
            Some(Thing::Store(s)) => s.last_opener.0,
            _ => 0,
        };
        assert_eq!(opener, pc);
    }
}

/// An event of any kind to `object`, due now, then a frame.
fn post(r: &mut Runner, lenient: &mut Lenient, caller: u32, object: u32, kind: u32, data: Data) {
    let s = &mut r.server;
    assert!(s.events.add_delta(&s.clock, 0, 0, caller, object, kind, data));
    r.frame(33_333, lenient);
}

/// Every kind reaches the door's, trigger's and item's lifts too (they ran no lift before: the
/// simulation's own paths took the door's open and close and the item's destroy, and a door's or
/// trigger's script events ran their slot's script).
#[test]
fn doors_triggers_and_items_take_their_events_through_flow() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures.first().copied().expect("the player");

    // A door that isn't linked: opened by the player, closed, its
    // user-defined number, its clicker, destroyed only when
    // destroyable.
    let d = find(&r, |t| matches!(t, Thing::Door(d) if d.linked_to_flags == 0 && d.visible_model != 0)).expect("a door");
    let state = |r: &Runner| match r.thing(d) {
        Some(Thing::Door(d)) => Some(d.current_open_state),
        _ => None,
    };
    post(&mut r, &mut lenient, pc, d, kind::OPEN_OBJECT, Data::None);
    assert!(matches!(state(&r), Some(1 | 2)), "opened: {:?}", state(&r));
    post(&mut r, &mut lenient, pc, d, kind::CLOSE_OBJECT, Data::None);
    assert_eq!(state(&r), Some(0));
    assert_eq!(r.server.state(d).and_then(|s| s.handler_fields.get(&(0x370, 4)).copied()), Some(pc));
    deliver(&mut r, &mut lenient, pc, d, ScriptEvent { kind: 0xb, integers: vec![77], ..ScriptEvent::default() });
    assert_eq!(call(&mut r, "GetUserDefinedEventNumber", &[], d), [Value::Int(77)]);
    deliver(&mut r, &mut lenient, pc, d, ScriptEvent { kind: 0x1e, objects: vec![pc], ..ScriptEvent::default() });
    assert_eq!(call(&mut r, "GetClickingObject", &[], d), [Value::Object(pc)]);
    r.server.state_mut(d).destroyable.0 = 0;
    post(&mut r, &mut lenient, pc, d, kind::DESTROY_OBJECT, Data::Int(1));
    assert!(r.object_kind(d).is_some(), "a door that isn't destroyable stays");
    r.server.state_mut(d).destroyable.0 = 1;
    post(&mut r, &mut lenient, pc, d, kind::DESTROY_OBJECT, Data::Int(1));
    assert!(r.object_kind(d).is_none(), "a destroyable door that isn't linked is deleted");

    // A transition (a trigger the player enters, or a linked door the player clicks): the area's
    // transition pending, the event again in 500 ms, then the module move - as tsl-sim's own
    // model of the two handlers' transition (transition.rs, written from the same code
    // separately) has it.
    let transition = find(&r, |t| match t {
        Thing::Trigger(t) => t.is_transition != 0 && t.linked_to_module.first().is_some_and(|&b| b != 0),
        Thing::Door(d) => matches!(d.linked_to_flags, 1 | 2) && d.linked_to_module.first().is_some_and(|&b| b != 0),
        _ => false,
    })
    .expect("201TEL has a transition to another module");
    let (link, module, event) = match r.thing(transition) {
        Some(Thing::Trigger(t)) => (t.linked_to.clone(), t.linked_to_module.clone(), 0xc),
        Some(Thing::Door(d)) => (d.linked_to.clone(), d.linked_to_module.clone(), 0x1e),
        _ => unreachable!(),
    };
    let mut pending = tsl_sim::transition::Pending::default();
    let traveller = tsl_sim::transition::Traveller { id: tsl_world::ObjectId(pc), player: true, leader: true, dead: false, party: false, hit_points: 1 };
    let lk = tsl_sim::transition::Link { transition: true, linked_to: &link, linked_to_module: &module };
    let first = tsl_sim::transition::on_event(&lk, Some(&traveller), false, true, 0, &mut pending);
    let tsl_sim::transition::Outcome::Starting { id } = first else { panic!("{first:?}") };
    let second = tsl_sim::transition::on_event(&lk, Some(&traveller), false, true, id, &mut pending);

    deliver(&mut r, &mut lenient, pc, transition, ScriptEvent { kind: event, objects: vec![pc], ..ScriptEvent::default() });
    let area = r.server.area_id();
    let field = |r: &Runner, f: (u16, u8)| r.server.state(area).and_then(|s| s.handler_fields.get(&f).copied());
    assert_eq!((field(&r, (0x2f8, 4)), field(&r, (0x2fd, 1))), (Some(1), Some(id as u32)));
    assert!(r.transitions.is_empty());
    for _ in 0..20 {
        r.frame(33_333, &mut lenient);
    }
    let tsl_sim::transition::Outcome::Go(destination) = second else { panic!("{second:?}") };
    assert_eq!(r.transitions, [destination]);
    assert_eq!(field(&r, (0x2f8, 4)), Some(0));

    // An item made on the player (a stack of three medpacs): a stack loses one (event 16), and
    // the destroy event takes it from its holder and deletes it.
    let made = call(&mut r, "CreateItemOnObject", &[Value::String("g_i_medeqpmnt01".into()), Value::Object(pc), Value::Int(3)], pc);
    let [Value::Object(item)] = made[..] else { panic!("{made:?}") };
    let size = tsl_sim::host::find_item(&r.server, item).map(|i| i.stack_size).expect("the item made");
    assert!(size >= 2, "a stack of {size}");
    post(&mut r, &mut lenient, item, item, 16, Data::None);
    assert_eq!(tsl_sim::host::find_item(&r.server, item).map(|i| i.stack_size), Some(size - 1));
    assert!(r.creature_of(pc).is_some_and(|c| c.data.inventory.iter().any(|i| i.object.id.0 == item)) || r.server.party.items.iter().any(|i| i.object.id.0 == item));
    post(&mut r, &mut lenient, pc, item, kind::DESTROY_OBJECT, Data::Int(1));
    assert!(tsl_sim::host::find_item(&r.server, item).is_none());
    assert!(r.object_kind(item).is_none());
}

/// A floor item (CreateObject's) destroyed leaves the area: the item's lift ends with
/// CSWSItem::RemoveFromArea (CSWSArea::RemoveObjectFromArea when GetArea answers an
/// area, SetArea(0), SetPosition(0, 0, 0)) and the deleting destructor. A floor item given to the
/// player (GiveItem: AddItem, then RemoveFromArea for an item that had no possessor) goes into
/// the party's repository and off the floor.
#[test]
fn a_floor_item_destroyed_or_taken_leaves_the_area() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures.first().copied().expect("the player");
    let on_floor = |r: &Runner, id: u32| {
        let a = r.server.area.as_ref().unwrap();
        (a.objects.contains_key(&tsl_world::ObjectId(id)), a.list.iter().any(|o| o.0 == id), a.things().any(|t| t.object().id.0 == id))
    };
    let floor = |r: &mut Runner| {
        let at = r.creature_of(r.server.party.creatures[0]).map(|c| c.data.object.position()).unwrap();
        let Answer::Push(l) = r.engine_call("Location", &[Value::Float(at[0]), Value::Float(at[1]), Value::Float(at[2]), Value::Float(0.0)], 0) else { panic!("Location") };
        let made = call(r, "CreateObject", &[Value::Int(2), Value::String("g_i_medeqpmnt01".into()), l[0].clone(), Value::Int(0)], 0);
        let [Value::Object(item)] = made[..] else { panic!("{made:?}") };
        item
    };

    let item = floor(&mut r);
    assert_eq!(on_floor(&r, item), (true, true, true));
    post(&mut r, &mut lenient, pc, item, kind::DESTROY_OBJECT, Data::Int(1));
    assert_eq!(on_floor(&r, item), (false, false, false), "a destroyed floor item stays in the area");
    assert!(tsl_sim::host::find_item(&r.server, item).is_none());
    assert!(r.object_kind(item).is_none());

    let item = floor(&mut r);
    call(&mut r, "GiveItem", &[Value::Object(item), Value::Object(pc)], 0);
    assert_eq!(on_floor(&r, item), (false, false, false), "a floor item given to the player stays in the area");
    let held = r.server.party.items.iter().find(|i| i.object.id.0 == item).or_else(|| r.creature_of(pc).and_then(|c| c.data.inventory.iter().find(|i| i.object.id.0 == item)));
    let held = held.expect("the party's repository holds the item given");
    assert_eq!(held.object.position, [0; 3], "RemoveFromArea's SetPosition(0, 0, 0)");
    assert_eq!(held.object.area.0, tsl_nwscript::commands::INVALID, "RemoveFromArea's SetArea(0)");
}

/// The player walking into 201TEL's linked door `urban` (open: the save has it so) as the
/// client's movement makes the server see it (UpdateSubareasOnMoveTo with
/// crossing, transitions off): 0x1e to the door for the party's leader through the
/// queue, the door's lift starting the transition (the area pending), the event again 500 ms on
/// and the module move to the door's LinkedTo in 202TEL (the install's own link: "from_201tel")
/// handed to a viewer in `Runner::transitions`. A party member walking in gets no event (the door
/// never enters its list) and moves nothing. redemption --play --scripts takes it from here.
#[test]
fn walking_into_a_linked_door_moves_the_game_to_its_module() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures.first().copied().expect("the player");
    let urban = find(&r, |t| matches!(t, Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(b"urban"))).expect("201TEL's door urban");
    let o = *r.server.area.as_ref().unwrap().door_outlines.get(&tsl_world::ObjectId(urban)).expect("the door's outline");
    let centre = [(o[0][0] + o[2][0]) / 2.0, (o[0][1] + o[2][1]) / 2.0, o[0][2]];
    let area = r.server.area_id();
    let pending = |r: &Runner| r.server.state(area).and_then(|s| s.handler_fields.get(&(0x2f8, 4)).copied()).unwrap_or(0);
    let holds = |r: &Runner, id: u32| r.server.state(id).is_some_and(|s| s.subareas.contains(&tsl_world::ObjectId(urban)));

    // A party member (not the leader) walking in: no event, the door not in its list.
    if let Some(&member) = r.server.party.creatures.get(1) {
        let from = r.thing(member).map(|t| t.object().position()).unwrap();
        r.update_subareas_on_move(member, from, centre, tsl_sim::subarea::Crossing::Walked, false);
        assert!(!holds(&r, member));
        for _ in 0..20 {
            r.frame(33_333, &mut lenient);
        }
        assert_eq!((pending(&r), r.transitions.len()), (0, 0), "a follower moved the game");
    }

    // The player, from where it stands to the outline's centre.
    let from = r.thing(pc).map(|t| t.object().position()).unwrap();
    assert!(!holds(&r, pc));
    r.update_subareas_on_move(pc, from, centre, tsl_sim::subarea::Crossing::Walked, false);
    assert!(holds(&r, pc));
    r.frame(33_333, &mut lenient);
    assert_eq!(pending(&r), 1, "the area's transition pending after the click");
    assert!(r.transitions.is_empty(), "the module move waits for the second event");
    for _ in 0..20 {
        r.frame(33_333, &mut lenient);
    }
    let expected = tsl_sim::transition::Destination { module: "202tel".into(), tag: b"from_201tel".to_vec() };
    assert_eq!(r.transitions, [expected]);
    assert_eq!(pending(&r), 0);
}

/// A trap trigger set off in the simulation: the trigger's lift hands an entered event on a trap
/// to lift (tsl-events trap.rs), which runs here over the simulation (the
/// creature's reputation and faction, its effect immunities and feats, its repository and slots
/// for the key). 201TEL's trigger `tr_droidint` made a trap with scripts that aren't in the
/// install (so `missing_scripts` names each one run).
#[test]
fn a_trap_trigger_goes_off_on_a_stranger_and_a_key_disarms_it() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures.first().copied().expect("the player");
    let pc_faction = r.creature_of(pc).unwrap().data.stats.faction;
    let make_trap = |r: &mut Runner, faction: u32, key: &[u8], auto_remove: u32| -> u32 {
        let id = find(r, |t| matches!(t, Thing::Trigger(t) if t.object.tag.eq_ignore_ascii_case(b"tr_droidint"))).expect("201TEL's trigger tr_droidint");
        let Some(Thing::Trigger(t)) = r.server.area.as_mut().unwrap().objects.get_mut(&tsl_world::ObjectId(id)) else { unreachable!() };
        t.is_trap = 1;
        t.is_transition = 0;
        t.faction = faction;
        t.creator = tsl_nwscript::commands::INVALID;
        t.trap_one_shot = 1;
        t.auto_remove_key = auto_remove;
        t.key_name = key.to_vec();
        t.scripts[1] = b"zz_trap_onenter".to_vec();
        t.scripts[4] = b"zz_trap_fired".to_vec();
        t.scripts[5] = b"zz_trap_disarmed".to_vec();
        id
    };
    let entered = |pc: u32| ScriptEvent { kind: 0xc, objects: vec![pc], ..ScriptEvent::default() };
    let ran = |r: &Runner, name: &str| r.stats.missing_scripts.get(name).copied().unwrap_or(0);

    // The trap's faction the player's: it doesn't go off.
    let t = make_trap(&mut r, pc_faction, b"", 0);
    deliver(&mut r, &mut lenient, pc, t, entered(pc));
    for _ in 0..3 {
        r.frame(33_333, &mut lenient);
    }
    assert_eq!((ran(&r, "zz_trap_fired"), ran(&r, "zz_trap_onenter")), (0, 0));
    assert!(r.object_kind(t).is_some());

    // A hostile faction, no key: OnTrapTriggered then ScriptOnEnter, and the one-shot trap goes.
    let hostile = if pc_faction == 1 { 2 } else { 1 };
    let t = make_trap(&mut r, hostile, b"zz_no_such_key", 0);
    deliver(&mut r, &mut lenient, pc, t, entered(pc));
    for _ in 0..3 {
        r.frame(33_333, &mut lenient);
    }
    assert_eq!((ran(&r, "zz_trap_fired"), ran(&r, "zz_trap_onenter"), ran(&r, "zz_trap_disarmed")), (1, 1, 0));
    assert!(r.object_kind(t).is_none(), "a one-shot trap set off is destroyed");

    // The key in the party's repository, AutoRemoveKey: disarmed (GetLastDisarmed the player),
    // the key taken and deleted, the trap destroyed though it is one-shot either way.
    let mut r2 = runner().unwrap();
    let (r, lenient) = (&mut r2.0, &mut r2.1);
    let made = call(r, "CreateItemOnObject", &[Value::String("g_i_medeqpmnt01".into()), Value::Object(pc), Value::Int(1)], pc);
    let [Value::Object(key)] = made[..] else { panic!("{made:?}") };
    let tag = tsl_sim::host::find_item(&r.server, key).map(|i| i.object.tag.clone()).expect("the key");
    assert!(!tag.is_empty());
    let t = make_trap(r, hostile, &tag, 1);
    deliver(r, lenient, pc, t, entered(pc));
    assert_eq!(r.server.state(t).and_then(|s| s.handler_fields.get(&(0x2e4, 4)).copied()), Some(pc), "GetLastDisarmed");
    for _ in 0..3 {
        r.frame(33_333, lenient);
    }
    assert_eq!((ran(r, "zz_trap_fired"), ran(r, "zz_trap_disarmed")), (0, 1));
    assert!(tsl_sim::host::find_item(&r.server, key).is_none(), "the key removed and deleted");
    assert!(r.object_kind(t).is_none());
}
