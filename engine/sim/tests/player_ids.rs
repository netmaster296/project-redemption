//! The player character's object id across module changes, as the engine gives it (the audit's runs saw
//! 0x7ffffffe after a second arrival in 104PER). Needs the install (skipped without it).

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::vm::Value;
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

/// A conversation played through, its last live reply taken each time (the one that ends it).
fn talk_out(r: &mut Runner, l: &mut Lenient) {
    for _ in 0..400 {
        let Some(owner) = dialogue::running(r) else { break };
        dialogue::advance(r, l, true, 30_000);
        if let Some(v) = dialogue::view(r)
            && let Some((link, _, _, _)) = v.replies.iter().rev().find(|x| x.3)
        {
            dialogue::reply(r, l, owner, dialogue::PLAYER, *link);
        }
        r.frame(33_333, l);
    }
}

/// A script's StartNewModule(module) carried out as redemption does it (module_change.rs's test).
fn move_to(r: &mut Runner, l: &mut Lenient, module: &str) {
    let mut args = vec![Value::String(module.to_string()), Value::String(String::new())];
    args.extend(std::iter::repeat_n(Value::String(String::new()), 6));
    r.engine_call("StartNewModule", &args, dialogue::player_creature(r));
    r.frame(33_333, l);
    let destination = r.transitions.drain(..).next_back().expect("the module change");
    r.server.enter_module_without_save(&destination.module, None).expect("the move");
    r.scripts.clear();
    tsl_sim::load::run_load(r, 0, l);
    for _ in 0..60 {
        r.frame(33_333, l);
    }
    talk_out(r, l);
}

#[test]
fn the_player_is_0x7fffffff_in_a_new_module_and_0x7ffffffe_in_one_entered_again() {
    let Some(game) = game() else { return };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::new_game(&game, "103PER", &bic(&game), 0).unwrap(), defs);
    let mut l = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut l);
    talk_out(&mut r, &mut l);
    assert_eq!(dialogue::player_creature(&r), 0x7fff_ffff);
    let mut seen = Vec::new();
    for module in ["104PER", "103PER", "104PER"] {
        move_to(&mut r, &mut l, module);
        assert!(r.server.module.name.eq_ignore_ascii_case(module), "{}", r.server.module.name);
        let pc = dialogue::player_creature(&r);
        assert_eq!(r.server.party.creatures.first(), Some(&pc));
        seen.push(pc);
    }
    // 104PER first, 103PER again and 104PER again (their saved counters:
    // 0x7ffffffe each time).
    assert_eq!(seen, [0x7fff_ffff, 0x7fff_fffe, 0x7fff_fffe]);
    assert!(r.thing(0x7fff_ffff).is_none(), "the first player object is gone");
}
