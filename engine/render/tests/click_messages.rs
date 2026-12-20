use std::path::{Path, PathBuf};

use glam::Vec3;
use tsl_nwscript::commands::actions::kind;
use tsl_render::input::{self, Context, Run};
use tsl_render::pick::{PickKind, PickObject};
use tsl_sim::Thing;
use tsl_sim::actions::Param;
use tsl_sim::script::Runner;
use tsl_world::ObjectId;

fn install() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map(PathBuf::from).or_else(tsl_render::steam_install)?;
    dir.join("chitin.key").is_file().then_some(dir)
}

fn runner(save: &str) -> Option<Runner> {
    let game = install()?;
    let save = Path::new(match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    if !save.is_dir() {
        eprintln!("no {}: skipped", save.display());
        return None;
    }
    let server = tsl_sim::server::Server::load_save(&game, &save).ok()?;
    let defs = tsl_sim::script::definitions(&game).ok()?;
    Some(Runner::new(server, defs))
}

fn tagged(r: &Runner, tag: &str, which: impl Fn(&Thing) -> bool) -> Option<u32> {
    let area = r.server.area.as_ref()?;
    area.list.iter().copied().find(|id| area.get(*id).is_some_and(|t| t.object().tag.eq_ignore_ascii_case(tag.as_bytes()) && which(t))).map(|id| id.0)
}

fn send(r: &mut Runner, pc: u32, frame: &[u8]) {
    let out = r.handle_client_frame(1, pc, frame);
    assert_eq!(out.handled.as_ref().map(|h| h.ret), Ok(Some(1)), "{out:?}");
}

fn first_node(r: &Runner, pc: u32) -> (u32, Vec<Param>) {
    let node = r.server.state(pc).and_then(|s| s.actions.nodes.front()).expect("an action queued on the player");
    (node.kind, node.params.clone())
}

#[test]
fn a_closed_door_s_click_queues_the_open_door_action() {
    let Some(mut r) = runner("851NIH") else { return };
    let pc = r.server.party.creatures[0];
    let door = tagged(&r, "ravagerdoor01", |t| matches!(t, Thing::Door(d) if d.current_open_state == tsl_sim::door::CLOSED)).expect("a closed ravager door");
    let Some(Thing::Door(d)) = r.server.area.as_ref().unwrap().get(ObjectId(door)) else { panic!() };
    let o = PickObject { id: door, kind: PickKind::Door { is_static: d.is_static != 0, open: false, plot: d.object.plot != 0, locked: d.locked != 0, trap_shown: false, trap_hostile: false }, position: Vec3::ZERO };
    let actions = input::default_actions(&o, &Context::default());
    assert_eq!(actions.first().map(|a| (a.kind, a.run, a.icon)), Some((input::action::OPEN_DOOR, Run::OpenDoor, "i_opendoor")));
    let frame = input::frame(Run::OpenDoor, door, false).unwrap();
    send(&mut r, pc, &frame);
    let (k, params) = first_node(&r, pc);
    assert_eq!(k, kind::OPEN_DOOR);
    assert_eq!(params.first(), Some(&Param::Object(door)));
}

#[test]
fn a_hostile_creature_s_click_attacks() {
    let Some(mut r) = runner("851NIH") else { return };
    let pc = r.server.party.creatures[0];
    let foe = tagged(&r, "sithcommandocs", |t| matches!(t, Thing::Creature(_))).expect("a commando");
    let o = PickObject { id: foe, kind: PickKind::Creature { dead: false, corpse: false, hostile: true, confused: false, seen: true }, position: Vec3::ZERO };
    assert_eq!(input::default_actions(&o, &Context::default()).first().map(|a| a.run), Some(Run::Attack));
    let frame = input::frame(Run::Attack, foe, false).unwrap();
    send(&mut r, pc, &frame);
    // AddAttackActions' queued path (the client's attack args: p8 0): the attack goes in the
    // combat round and the combat action (0x3f, Int 1) at the queue's head.
    let (k, params) = first_node(&r, pc);
    assert_eq!((k, params), (kind::COMBAT, vec![Param::Int(1)]));
}

#[test]
fn a_friend_s_click_talks() {
    let Some(mut r) = runner("201TEL") else { return };
    let pc = r.server.party.creatures[0];
    let atton = tagged(&r, "atton", |t| matches!(t, Thing::Creature(_))).expect("Atton");
    let frame = input::frame(Run::Talk, atton, false).unwrap();
    send(&mut r, pc, &frame);
    let (k, params) = first_node(&r, pc);
    assert_eq!(k, kind::DIALOG_OBJECT);
    // The handler's parameters: the target, "", 0, 1, 0, OBJECT_INVALID.
    assert_eq!(params, vec![Param::Object(atton), Param::String(Vec::new()), Param::Int(0), Param::Int(1), Param::Int(0), Param::Object(0x7f00_0000)]);
}

#[test]
fn a_useable_placeable_s_click_uses_it() {
    let Some(mut r) = runner("201TEL") else { return };
    let pc = r.server.party.creatures[0];
    let Some(p) = r.server.area.as_ref().unwrap().list.iter().copied().find(|id| matches!(r.server.area.as_ref().unwrap().get(*id), Some(Thing::Placeable(p)) if p.useable != 0)) else {
        eprintln!("no useable placeable: skipped");
        return;
    };
    let frame = input::frame(Run::Use, p.0, false).unwrap();
    send(&mut r, pc, &frame);
    let (k, params) = first_node(&r, pc);
    assert_eq!(k, kind::USE_OBJECT);
    assert_eq!(params.first(), Some(&Param::Object(p.0)));
}

/// The target menu's and the action bar's activations (play_input.rs `run_entry`): a feat attack
/// queues the combat action as the plain attack
/// does; a cast and an item use are read whole by
/// the server's handler, which asks the cast or the use with the frame's fields.
#[test]
fn the_slots_messages_reach_the_handler() {
    let Some(mut r) = runner("851NIH") else { return };
    let pc = r.server.party.creatures[0];
    let foe = tagged(&r, "sithcommandocs", |t| matches!(t, Thing::Creature(_))).expect("a commando");
    send(&mut r, pc, &input::attack_frame(foe, 8));
    assert_eq!(first_node(&r, pc).0, kind::COMBAT);
    r.clear_all_actions(pc, true);
    let cast = r.handle_client_frame(1, pc, &input::cast_frame(28, 0, pc));
    let text = format!("{cast:?}");
    assert!(cast.handled.is_ok() && text.contains("CanCast") || text.contains("AddCastSpellActions"), "{text}");
    // Any id: the handler reads the frame whatever the item is, and the server's UseItem (run by the simulation since
    // fix4-set-mine-and-blast) finds no such item: it answers 0 and the client is told the item can't be used (feedback 0x17).
    let item = 0x123;
    let used = r.handle_client_frame(1, pc, &input::use_item_frame(item, foe, [1.0, 2.0, 3.0]));
    let text = format!("{used:?}");
    let handled = used.handled.as_ref().expect("the use-item message is read whole");
    let objects: Vec<u32> = handled.reads.iter().filter(|r| format!("{:?}", r.kind) == "Object").map(|r| r.value).collect();
    assert_eq!(objects, [item, foe], "the item and the target are the frame's objects: {text}");
    assert!(used.sent.iter().any(|c| matches!(c, tsl_net::toserver::Call::Feedback { kind: 0x17, .. })), "{text}");
    assert!(used.unmodelled.is_empty(), "{text}");
}
