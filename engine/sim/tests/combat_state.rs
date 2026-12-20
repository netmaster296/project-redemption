use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, Quiet, Runner};
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn scene() -> Option<(Runner, u32)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("101PER");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 101PER test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    let r = Runner::new(server, defs);
    let pc = tsl_sim::dialogue::player_creature(&r);
    Some((r, pc))
}

fn int(a: Answer) -> i32 {
    match a {
        Answer::Push(v) => match v.as_slice() {
            [Value::Int(i)] => *i,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn in_combat(r: &mut Runner, c: u32, only_real: Option<i32>) -> i32 {
    let mut args = vec![Value::Object(c)];
    args.extend(only_real.map(Value::Int));
    int(r.engine_call("GetIsInCombat", &args, c))
}

/// : as it is; with bOnlyCountReal set, 0 unless the byte is 1; with one argument the integer is not
/// popped (0). Before round 6 the simulation's answer ignored the second argument: (c, 1) was answered as (c, 0).
#[test]
fn get_is_in_combat_honours_only_count_real() {
    let Some((mut r, pc)) = scene() else { return };
    assert_eq!((in_combat(&mut r, pc, Some(0)), in_combat(&mut r, pc, Some(1))), (0, 0), "out of combat");
    tsl_sim::combat::set_combat_state(&mut r, pc, 1, 2, 0, &mut Quiet);
    assert_eq!(tsl_sim::combat::field(&r, pc, tsl_sim::combat::COMBAT_STATE_BYTE), 2, "SetCombatState wrote = the kind");
    assert_eq!(in_combat(&mut r, pc, Some(0)), 1, "GetIsInCombat(c, FALSE)");
    assert_eq!(in_combat(&mut r, pc, None), 1, "GetIsInCombat(c): the integer not popped");
    assert_eq!(in_combat(&mut r, pc, Some(1)), 0, "GetIsInCombat(c, TRUE) with = 2");
    // A real attack's kind 1: 1, and it stays 1 when the state is entered again with another kind.
    tsl_sim::combat::set_combat_state(&mut r, pc, 1, 1, 0, &mut Quiet);
    assert_eq!(in_combat(&mut r, pc, Some(1)), 1, "GetIsInCombat(c, TRUE) with = 1");
    tsl_sim::combat::set_combat_state(&mut r, pc, 1, 2, 0, &mut Quiet);
    assert_eq!(tsl_sim::combat::field(&r, pc, tsl_sim::combat::COMBAT_STATE_BYTE), 1, "kept at 1");
    assert_eq!(in_combat(&mut r, pc, Some(1)), 1);
    tsl_sim::combat::set_combat_state(&mut r, pc, 0, 1, 0, &mut Quiet);
    assert_eq!(tsl_sim::combat::field(&r, pc, tsl_sim::combat::COMBAT_STATE_BYTE), 0);
    assert_eq!((in_combat(&mut r, pc, Some(0)), in_combat(&mut r, pc, Some(1))), (0, 0));
    // Not a creature: 0.
    let door = r.server.area.as_ref().and_then(|a| a.things().find_map(|t| matches!(t, Thing::Door(_)).then(|| t.object().id.0))).expect("a door");
    assert_eq!(in_combat(&mut r, door, Some(0)), 0);
}

#[test]
fn set_fake_combat_state_goes_through_set_combat_state() {
    let Some((mut r, pc)) = scene() else { return };
    let done = r.engine_call("SetFakeCombatState", &[Value::Object(pc), Value::Int(1)], pc);
    assert!(matches!(done, Answer::Push(_)), "{done:?}");
    assert_eq!(in_combat(&mut r, pc, Some(0)), 1, "in combat");
    assert_eq!(in_combat(&mut r, pc, Some(1)), 0, "but not for real");
    let done = r.engine_call("SetFakeCombatState", &[Value::Object(pc), Value::Int(0)], pc);
    assert!(matches!(done, Answer::Push(_)), "{done:?}");
    assert_eq!(in_combat(&mut r, pc, Some(0)), 0, "out of combat again (the state was 2)");
    // A real combat is not ended by SetFakeCombatState(c, FALSE): its byte is 1, not 2.
    tsl_sim::combat::set_combat_state(&mut r, pc, 1, 1, 0, &mut Quiet);
    let _ = r.engine_call("SetFakeCombatState", &[Value::Object(pc), Value::Int(0)], pc);
    assert_eq!(in_combat(&mut r, pc, Some(1)), 1, "a real combat stays");
}

#[test]
fn the_door_sabers_message_queues_action_0x43_at_a_locked_door() {
    let Some((mut r, pc)) = scene() else { return };
    let area = r.server.area.as_ref().expect("101PER");
    let door_tagged = |tag: &[u8]| area.things().find_map(|t| matches!(t, Thing::Door(d) if d.object.tag.eq_ignore_ascii_case(tag)).then(|| t.object().id.0));
    let locked = door_tagged(b"medbaydoor").expect("MedBayDoor");
    assert!(matches!(r.thing(locked), Some(Thing::Door(d)) if d.locked != 0), "MedBayDoor is locked in the test save");
    let open = area
        .things()
        .find_map(|t| match t {
            Thing::Door(d) if d.locked == 0 => Some(d.object.id.0),
            _ => None,
        })
        .expect("an unlocked door");
    let kinds = |r: &Runner| r.server.state(pc).map_or(Vec::new(), |s| s.actions.nodes.iter().map(|n| n.kind).collect::<Vec<_>>());
    r.clear_all_actions(pc, true);
    let out = r.handle_client_frame(1, pc, &tsl_net::toserver::client::input_25(open));
    assert_eq!(out.handled.as_ref().ok().map(|h| h.ret), Some(Some(1)), "{out:?}");
    assert_eq!(kinds(&r), Vec::<u32>::new(), "nothing for an unlocked door");
    let out = r.handle_client_frame(1, pc, &tsl_net::toserver::client::input_25(locked));
    assert_eq!(out.handled.as_ref().ok().map(|h| h.ret), Some(Some(1)), "{out:?}");
    assert!(out.unmodelled.is_empty(), "is modelled: {:?}", out.unmodelled);
    assert_eq!(kinds(&r), [0x43], "the door saber's action");
    let params = r.server.state(pc).and_then(|s| s.actions.nodes.front()).map(|n| n.params.clone());
    assert_eq!(params, Some(vec![tsl_sim::actions::Param::Object(locked)]), "its one object parameter, the door");
}
