//! T3-M4's faction.
//!
//! Needs the install (skipped without it); a new game with no save behind it.

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::events::{Data, ScriptEvent, kind};
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;
use tsl_world::chargen::{Character, Rand, Tables};

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

/// The character generation's quick character (as new_game_session.rs makes it): a .bic with no FactionID.
fn bic(game: &Path) -> Vec<u8> {
    let res = tsl_sim::lifecycle::base_resources(game).unwrap();
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("the tables");
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    c.set_name(b"Meetra Surik").unwrap();
    c.bic(&t)
}

fn new_game(game: &Path, module: &str) -> (Runner, Lenient) {
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(Server::new_game(game, module, &bic(game), 0).expect("the new game starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    (r, lenient)
}

fn int(r: &mut Runner, name: &str, args: &[Value]) -> i32 {
    match r.engine_call(name, args, INVALID) {
        Answer::Push(v) => match v.as_slice() {
            [Value::Int(i)] => *i,
            other => panic!("{name}: {other:?}"),
        },
        other => panic!("{name}: {other:?}"),
    }
}

fn faction_of(r: &Runner, id: u32) -> u32 {
    r.server.area.as_ref().unwrap().creature(ObjectId(id)).expect("the creature is in the area").data.stats.faction
}

/// 001EBO's a_bet3m4 as the script makes the calls.
fn become_t3m4(r: &mut Runner) {
    assert_eq!(int(r, "AddAvailableNPCByTemplate", &[Value::Int(8), Value::String("p_t3m4".into())]), 1);
    assert_eq!(int(r, "SwitchPlayerCharacter", &[Value::Int(8)]), 1);
}

#[test]
fn the_new_games_player_is_in_the_pc_faction() {
    let Some(game) = game() else { return };
    let (r, _) = new_game(&game, "001EBO");
    let pc = r.server.party.controlled_creature();
    assert_eq!(faction_of(&r, pc), 0, "PostProcess's AddMember on the PC faction gives the player faction 0, not the .bic's missing FactionID");
}

#[test]
fn t3m4_made_available_joins_the_players_faction() {
    let Some(game) = game() else { return };
    let (mut r, _) = new_game(&game, "001EBO");
    become_t3m4(&mut r);
    let pc = r.server.party.controlled_creature();
    assert_eq!(r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.tag.to_ascii_uppercase(), b"T3M4".to_vec(), "the player plays T3-M4");
    assert_eq!(faction_of(&r, pc), 0, "AddMember put him in the player's faction (his template says 2)");
}

/// The join is conditional in the engine: a player whose faction has no CSWSFaction (the.bic's old 0xffff)
/// leaves the joiner in the template's faction, 2, and the line says why.
#[test]
fn a_player_without_a_faction_object_leaves_t3m4_his_templates_faction() {
    let Some(game) = game() else { return };
    let (mut r, _) = new_game(&game, "001EBO");
    let pc = r.server.party.controlled_creature();
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.stats.faction = 0xffff;
    }
    become_t3m4(&mut r);
    let t3m4 = r.server.party.controlled_creature();
    assert_eq!(faction_of(&r, t3m4), 2, "no AddMember: the faction p_t3m4 carries");
    assert!(
        r.server.presentation.log.iter().any(|l| l.contains("no join into the player's faction") && l.contains("0xffff")),
        "the refused join is logged with its reason: {:?}",
        r.server.presentation.log
    );
}

/// (tsl-events handlers/trap.rs `sets_off`): a trap trigger whose creator is a creature with a faction
/// asks the reputation of the creature that entered toward the creator, and a friend (above 90) does not set it off.
/// T3-M4 entering the trigger of his own mine is such a friend once he has a faction.
#[test]
fn the_mine_t3m4_sets_does_not_go_off_for_him() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game(&game, "001EBO");
    become_t3m4(&mut r);
    let pc = r.server.party.controlled_creature();
    let trigger = r.server.area.as_ref().unwrap().things().find(|t| matches!(t, Thing::Trigger(_))).map(|t| t.object().id.0).expect("a trigger in 001EBO");
    let own_faction = faction_of(&r, pc);
    let Some(Thing::Trigger(t)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(trigger)) else { unreachable!() };
    // AIActionSetMine's trigger (tsl-actions mines.rs spawn_mine): the creator's faction, the creator, one shot.
    t.is_trap = 1;
    t.is_transition = 0;
    t.faction = own_faction;
    t.creator = pc;
    t.trap_one_shot = 1;
    t.auto_remove_key = 0;
    t.key_name = Vec::new();
    t.scripts[1] = b"zz_trap_onenter".to_vec();
    t.scripts[4] = b"zz_trap_fired".to_vec();
    let entered = ScriptEvent { kind: 0xc, objects: vec![pc], ..ScriptEvent::default() };
    let s = &mut r.server;
    assert!(s.events.add_delta(&s.clock, 0, 0, pc, trigger, kind::SIGNAL_EVENT, Data::Script(entered)));
    for _ in 0..4 {
        r.frame(33_333, &mut lenient);
    }
    let ran = |name: &str| r.stats.missing_scripts.get(name).copied().unwrap_or(0);
    assert_eq!((ran("zz_trap_fired"), ran("zz_trap_onenter")), (0, 0), "his own mine does not go off for him");
    assert!(r.object_kind(trigger).is_some(), "the mine is still laid");
}
