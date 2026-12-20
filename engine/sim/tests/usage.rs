use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::commands::actions::kind;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::actions::Param;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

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

fn placeable(r: &Runner, tag: &[u8]) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    area.things()
        .find_map(|t| match t {
            Thing::Placeable(p) if p.object.tag.eq_ignore_ascii_case(tag) => Some(p.object.id.0),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no placeable {}", String::from_utf8_lossy(tag)))
}

/// Frames of 1/30 s until the creature's queue is empty (at most `max`).
fn run_queue(r: &mut Runner, lenient: &mut Lenient, id: u32, max: u32) -> u32 {
    for frame in 0..max {
        if r.server.state(id).is_none_or(|s| s.actions.nodes.is_empty()) && frame > 0 {
            return frame;
        }
        r.frame(33_333, lenient);
    }
    max
}

fn last_used_by(r: &mut Runner, placeable: u32) -> u32 {
    match call(r, "GetLastUsedBy", &[], placeable).as_slice() {
        [Value::Object(o)] => *o,
        other => panic!("GetLastUsedBy: {other:?}"),
    }
}

#[test]
fn the_player_walks_to_a_terminal_and_uses_it() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let terminal = placeable(&r, b"termairlock1a");
    assert_eq!(last_used_by(&mut r, terminal), INVALID, "nobody has used it");
    // The terminal is 17 m from the start, past what the pathfinder plans from there:
    // start a few metres from it, on the way the player would come.
    let (from, to) = (r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position(), r.server.area.as_ref().unwrap().get(ObjectId(terminal)).unwrap().object().position());
    let along = |t: f32| [to[0] + (from[0] - to[0]) * t, to[1] + (from[1] - to[1]) * t, to[2] + (from[2] - to[2]) * t];
    r.set_position(pc, along(0.25));
    assert!(call(&mut r, "ActionInteractObject", &[Value::Object(terminal)], pc).is_empty());
    // (The client's party gave the player the follow-leader action, which fails at its update.)
    let queued = r.server.state(pc).unwrap().actions.nodes.iter().filter(|n| n.kind != kind::FOLLOW_LEADER).map(|n| (n.kind, n.params.clone())).collect::<Vec<_>>();
    assert_eq!(queued, [(kind::USE_OBJECT, vec![Param::Object(terminal)])]);

    let frames = run_queue(&mut r, &mut lenient, pc, 900);
    assert!(frames < 900, "the queue ran out: {:?}", r.server.state(pc).unwrap().actions.nodes);
    // The use walked there (the player stands within the terminal's use range) and the OnUsed
    // event (delivered with the next frame's events) noted the user.
    r.frame(33_333, &mut lenient);
    assert_eq!(last_used_by(&mut r, terminal), pc);
    let area = r.server.area.as_ref().unwrap();
    let (at, to) = (area.creature(ObjectId(pc)).unwrap().data.object.position(), area.get(ObjectId(terminal)).unwrap().object().position());
    let d = ((at[0] - to[0]).powi(2) + (at[1] - to[1]).powi(2)).sqrt();
    assert!(d < 3.0, "the player {at:?} stands {d} m from the terminal {to:?}");
    // Using it never made anything else: the walk, the radius check, the facing and the wait
    // all ran, the stats say none was unmodelled.
    assert!(r.stats.actions_not_modelled.is_empty(), "{:?}", r.stats.actions_not_modelled);
}

#[test]
fn a_placeable_that_is_not_useable_fails_and_a_container_opens_over_two_runs() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let terminal = placeable(&r, b"termairlock1a");
    // Not useable: the use fails, no OnUsed.
    if let Some(Thing::Placeable(p)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(terminal)) {
        p.useable = 0;
    }
    // Stand next to it so the walk doesn't matter.
    let to = r.server.area.as_ref().unwrap().get(ObjectId(terminal)).unwrap().object().position();
    r.set_position(pc, [to[0] + 0.8, to[1], to[2]]);
    call(&mut r, "ActionInteractObject", &[Value::Object(terminal)], pc);
    run_queue(&mut r, &mut lenient, pc, 300);
    r.frame(33_333, &mut lenient);
    assert_eq!(last_used_by(&mut r, terminal), INVALID, "a placeable that isn't useable isn't used");

    // The locker (a locked container, no key): used, it stays shut, and its OnUsed notes the
    // user; unlocked, the first run starts opening it and waits, the second ends it.
    let locker = placeable(&r, b"ith_locker");
    let to = r.server.area.as_ref().unwrap().get(ObjectId(locker)).unwrap().object().position();
    r.set_position(pc, [to[0] + 0.8, to[1], to[2]]);
    call(&mut r, "ActionInteractObject", &[Value::Object(locker)], pc);
    run_queue(&mut r, &mut lenient, pc, 300);
    r.frame(33_333, &mut lenient);
    assert!(!r.server.state(locker).unwrap().placeable_opening, "a locked container isn't opened without its key");
    assert_eq!(last_used_by(&mut r, locker), pc, "its OnUsed still noted the user");
    r.set_locked(locker, false);
    call(&mut r, "ActionInteractObject", &[Value::Object(locker)], pc);
    r.run_actions(pc, &mut lenient);
    let after_first = r.server.state(pc).unwrap().actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>();
    assert!(r.server.state(locker).unwrap().placeable_opening, "the opening has started");
    assert_eq!(after_first.first(), Some(&kind::WAIT), "{after_first:?}: the wait for the animation, then the use again");
    assert_eq!(after_first.get(1), Some(&kind::USE_OBJECT));
    run_queue(&mut r, &mut lenient, pc, 300);
    r.frame(33_333, &mut lenient);
    assert!(!r.server.state(locker).unwrap().placeable_opening, "opened");
    assert_eq!(last_used_by(&mut r, locker), pc, "its OnUsed noted the user");
}

#[test]
fn equip_and_unequip_queue_replace_and_move_the_armour() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let (mask, item) = {
        let c = r.creature_of(pc).unwrap();
        let (mask, i) = c.data.equipment.iter().find(|(m, _)| *m == 2).expect("the player wears armour").clone();
        (mask, i.object.id.0)
    };
    assert_eq!(mask, 2, "the body slot's bit");
    let worn = |r: &Runner| r.creature_of(pc).unwrap().data.equipment.iter().any(|(_, i)| i.object.id.0 == item);
    let carried = |r: &Runner| r.server.party.items.iter().any(|i| i.object.id.0 == item);
    assert!(worn(&r) && !carried(&r));

    // ActionUnequipItem(item): action 0xb with the item, no container and the flag.
    call(&mut r, "ActionUnequipItem", &[Value::Object(item), Value::Int(1)], pc);
    let node = r.server.state(pc).unwrap().actions.nodes.back().cloned().unwrap();
    assert_eq!((node.kind, node.params), (kind::UNEQUIP_ITEM, vec![Param::Object(item), Param::Object(INVALID), Param::Int(1), Param::Int(0), Param::Int(0)]));
    // A second one for the same item replaces it rather than queueing again (and writes its flag
    // over the container's place, as the code does).
    call(&mut r, "ActionUnequipItem", &[Value::Object(item), Value::Int(0)], pc);
    assert_eq!(r.server.state(pc).unwrap().actions.nodes.iter().filter(|n| n.kind == kind::UNEQUIP_ITEM).count(), 1);
    // RunUnequip then takes that 0 for the container: no item the creature holds has the id, so
    // it refuses (the game's quirk) and the action fails.
    r.run_actions(pc, &mut lenient);
    assert!(worn(&r) && !carried(&r), "refused: the container's place holds the flag");
    assert!(r.server.state(pc).unwrap().actions.nodes.is_empty());
    // Queued once, it comes off into the party's items (RunUnequip answers 1: the player's
    // creature has a client).
    call(&mut r, "ActionUnequipItem", &[Value::Object(item), Value::Int(1)], pc);
    r.run_actions(pc, &mut lenient);
    assert!(!worn(&r) && carried(&r), "the armour is in the party's items now");
    assert!(r.server.state(pc).unwrap().actions.nodes.is_empty());

    // ActionEquipItem(item, INVENTORY_SLOT_BODY = 1, instant): action 8 with the slot's bit.
    call(&mut r, "ActionEquipItem", &[Value::Object(item), Value::Int(1), Value::Int(1)], pc);
    let node = r.server.state(pc).unwrap().actions.nodes.back().cloned().unwrap();
    assert_eq!((node.kind, node.params.clone()), (kind::EQUIP_ITEM, vec![Param::Object(item), Param::Int(2), Param::Int(1)]));
    // The same item again, another slot: one action, the new slot.
    call(&mut r, "ActionEquipItem", &[Value::Object(item), Value::Int(4), Value::Int(0)], pc);
    let queued: Vec<_> = r.server.state(pc).unwrap().actions.nodes.iter().filter(|n| n.kind == kind::EQUIP_ITEM).map(|n| n.params.clone()).collect();
    assert_eq!(queued, [vec![Param::Object(item), Param::Int(0x10), Param::Int(0)]]);
    // Armour doesn't go in the right hand: the handler fails and nothing moves.
    r.run_actions(pc, &mut lenient);
    assert!(!worn(&r) && carried(&r), "refused: the base item's EquipableSlots don't have that slot");
    // A slot the script can't name does nothing; the body slot works.
    call(&mut r, "ActionEquipItem", &[Value::Object(item), Value::Int(99), Value::Int(0)], pc);
    assert!(r.server.state(pc).unwrap().actions.nodes.is_empty());
    call(&mut r, "ActionEquipItem", &[Value::Object(item), Value::Int(1), Value::Int(0)], pc);
    r.run_actions(pc, &mut lenient);
    assert!(worn(&r) && !carried(&r), "worn again");
    assert_eq!(r.creature_of(pc).unwrap().data.equipment.iter().find(|(_, i)| i.object.id.0 == item).map(|(m, _)| *m), Some(2));
}
