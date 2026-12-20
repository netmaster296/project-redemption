//! Every answer 3 (failed) a handler gives names the game's test that gave it (the address of its
//! failure exit), in the log line `action_log::failed` writes: the move checks and the handlers of
//! tsl-actions, as the use, the doors and the move already did. A new game's 001EBO, the install
//! needed (skipped without it).

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::commands::actions::kind;
use tsl_sim::actions::Param;
use tsl_sim::dialogue;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::chargen::{Character, Rand, Tables};

fn game() -> Option<PathBuf> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    if !game.join("chitin.key").exists() {
        eprintln!("no install; skipped");
        return None;
    }
    Some(game)
}

fn bic(game: &Path) -> Vec<u8> {
    let res = tsl_sim::lifecycle::base_resources(game).unwrap();
    let t = Tables::load(|name| res.read(name, ResType(2017)).ok().flatten()).expect("the tables");
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    c.set_name(b"Meetra Surik").unwrap();
    c.bic(&t)
}

fn new_game(game: &Path) -> (Runner, Lenient) {
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(Server::new_game(game, "001EBO", &bic(game), 0).expect("the new game starts"), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    (r, lenient)
}

fn frames(r: &mut Runner, lenient: &mut Lenient, n: u32) {
    for _ in 0..n {
        r.frame(33_333, lenient);
    }
}

fn log(r: &Runner) -> Vec<String> {
    r.server.presentation.log.iter().filter(|l| l.starts_with("actions: ")).cloned().collect()
}

/// The new game's a_bet3m4 (001EBO's OnEnter, its subroutine ) takes T3-M4's right-hand
/// item (GetItemInSlot(4)), assigns him ActionUnequipItem(item, TRUE) and destroys the item at
/// once (DestroyObject, delay 0). The destroy event goes before T3-M4's actions run, so RunUnequip
/// finds no item and AIActionUnequipItem answers 3
/// at : the game's own answer, and the line says why.
#[test]
fn the_new_games_unequip_of_t3m4_fails_as_game_does_and_says_why() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game(&game);
    frames(&mut r, &mut lenient, 90);
    let lines = log(&r);
    let line = lines.iter().find(|l| l.contains("AIActionUnequipItem") && l.contains("failed")).unwrap_or_else(|| panic!("{lines:#?}"));
    assert!(line.contains("RunUnequip answered 0") && line.contains("internal"), "{line}");
    let item = 0xd6;
    assert!(line.contains(&format!("on {item:#x}")), "{line}");
    assert!(tsl_sim::host::find_item(&r.server, item).is_none(), "a_bet3m4 destroyed the item");
}

/// A move check and two tsl-actions handlers queued on the player with targets that are not
/// there (each on a new game of its own): each failure names its exit.
#[test]
fn failed_checks_and_handlers_name_expected_exit() {
    let Some(game) = game() else { return };
    let nothing = 0x7ff0_0000;
    for (k, params, exit) in [
        (kind::CHANGE_FACING_OBJECT, vec![Param::Object(nothing)], "AIActionChangeFacingObject: the target is not a game object (GetGameObject)"),
        (kind::GIVE_ITEM, vec![Param::Object(nothing), Param::Object(nothing)], "AIActionGiveItem: the receiver is not a game object"),
        (kind::JUMP_TO_OBJECT, vec![Param::Object(nothing)], "AIActionJumpToObject: the target is not a game object (GetGameObject, AsSWSObject)"),
    ] {
        let (mut r, mut lenient) = new_game(&game);
        frames(&mut r, &mut lenient, 3);
        let pc = dialogue::player_creature(&r);
        r.server.presentation.log.clear();
        r.queue_mut(pc).add_to_front(k, 0x7000, params);
        frames(&mut r, &mut lenient, 10);
        let lines = log(&r);
        assert!(lines.iter().any(|l| l.contains("failed, RunActions deletes it") && l.contains(exit)), "{exit}: {lines:#?}");
    }
}
