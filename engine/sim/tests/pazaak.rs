//! PlayPazaak and GetLastPazaakResult on the simulation (pazaak.rs), on the 201TEL save (skipped
//! without the install and the saves). The numbers are worked out from and
//! not from the code under test.

use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::pazaak;
use tsl_sim::script::{Answer, Runner};
use tsl_sim::server::Server;

fn runner() -> Option<Runner> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    let save = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    Some(Runner::new(server, defs))
}

fn credits(r: &Runner) -> i64 {
    r.server.party.table.as_ref().unwrap().credits
}

fn result(r: &mut Runner) -> i32 {
    match r.engine_call("GetLastPazaakResult", &[], 0x7f00_0000) {
        Answer::Push(v) => match v[0] {
            Value::Int(i) => i,
            _ => panic!("not an int"),
        },
        _ => panic!("not answered"),
    }
}

#[test]
fn play_pazaak_clips_the_wager_to_the_credits_and_a_second_call_is_refused() {
    let Some(mut r) = runner() else { return };
    let pc = r.server.party.controlled_creature();
    let have = credits(&r) as i32;
    r.engine_call("PlayPazaak", &[Value::Int(12), Value::String("endscript".into()), Value::Int(have + 500), Value::Int(1)], pc);
    let opens = pazaak::take_opens(&mut r);
    assert_eq!(opens.len(), 1);
    assert_eq!((opens[0].deck, opens[0].max_wager, opens[0].tutorial), (12, have, true));
    assert_eq!(opens[0].opponent, 0x7f00_0000);
    // While a game is on, another PlayPazaak does nothing.
    r.engine_call("PlayPazaak", &[Value::Int(3), Value::String("x".into()), Value::Int(10)], pc);
    assert!(pazaak::take_opens(&mut r).is_empty());
    assert_eq!(result(&mut r), 0);
}

#[test]
fn a_win_adds_the_wager_a_loss_takes_it_and_never_below_nothing() {
    let Some(mut r) = runner() else { return };
    let pc = r.server.party.controlled_creature();
    let have = credits(&r);
    r.engine_call("PlayPazaak", &[Value::Int(10), Value::String(String::new()), Value::Int(100)], pc);
    pazaak::take_opens(&mut r);
    pazaak::finish(&mut r, true, 40);
    assert_eq!(credits(&r), have + 40);
    assert_eq!(result(&mut r), 1);
    // The game is over: another can start, and a loss takes the stake.
    r.engine_call("PlayPazaak", &[Value::Int(10), Value::String(String::new()), Value::Int(100)], pc);
    assert_eq!(pazaak::take_opens(&mut r).len(), 1);
    pazaak::finish(&mut r, false, 40);
    assert_eq!(credits(&r), have);
    assert_eq!(result(&mut r), 0);
    r.engine_call("PlayPazaak", &[Value::Int(10), Value::String(String::new()), Value::Int(1)], pc);
    pazaak::take_opens(&mut r);
    pazaak::finish(&mut r, false, 1_000_000);
    assert_eq!(credits(&r), 0, "a loss leaves 0 at least");
}
