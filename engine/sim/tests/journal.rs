//! The quest journal's routines over the 201TEL test save (needs the install and the save;
//! skipped without them): the save's journal loaded through SetState / the day / the time,
//! AddJournalQuestEntry's rules (a state further on only, unless overriding; the experience
//! given once per step; the day and time from the world clock), GetJournalEntry,
//! RemoveJournalQuestEntry and the table's JNL_Entries following the journal.

use std::path::PathBuf;

use tsl_formats::ResType;
use tsl_journal::{Sent, changed};
use tsl_nwscript::vm::Value;
use tsl_sim::script::{Answer, Runner};
use tsl_sim::server::Server;
use tsl_world::c2da::C2da;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    Some(Runner::new(server, defs))
}

fn call(r: &mut Runner, name: &str, args: &[Value]) -> Vec<Value> {
    let me = r.server.party.creatures[0];
    match r.engine_call(name, args, me) {
        Answer::Push(v) => v,
        other => panic!("{name}: {other:?}"),
    }
}

fn s(t: &str) -> Value {
    Value::String(t.into())
}

fn state(r: &mut Runner, plot: &str) -> i32 {
    match call(r, "GetJournalEntry", &[s(plot)])[..] {
        [Value::Int(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

#[test]
fn the_saved_journal_loads_into_the_same_entries() {
    let Some(mut r) = runner() else { return };
    let table = r.server.party.table.clone().expect("the save's party table");
    assert!(!table.journal.is_empty());
    let j = &r.server.party.journal;
    assert_eq!(j.entries.len(), table.journal.len());
    for (e, saved) in j.entries.iter().zip(&table.journal) {
        assert_eq!((e.plot.as_deref(), e.state as i64, e.date as i64, e.time as i64), (Some(saved.plot_id.as_bytes()), saved.state, saved.date, saved.time));
    }
    // The saved plots global.jrl knows (97 of 201TEL's 110; the others are states kept for
    // conversations, m4t3, hk01, ...) have their category's name from the file.
    assert_eq!((j.entries.len(), j.entries.iter().filter(|e| e.name.strref != u32::MAX).count()), (110, 97));
    let first = table.journal[0].clone();
    assert_eq!(state(&mut r, &first.plot_id.to_ascii_uppercase()), first.state as i32, "CompareNoCase");
    assert!(r.server.party.journal_sent.is_empty(), "a load tells no one");
}

#[test]
fn add_journal_quest_entry_steps_forward_and_gives_the_experience_once() {
    let Some(mut r) = runner() else { return };
    let plot = "tutorial_garage";
    assert_eq!(state(&mut r, plot), 90, "the 201TEL save has the prologue's quest done");
    let before = r.server.party.journal.entries.len();
    assert!(call(&mut r, "RemoveJournalQuestEntry", &[s("TUTORIAL_GARAGE")]).is_empty());
    assert_eq!((state(&mut r, plot), r.server.party.journal.entries.len()), (0, before - 1));
    assert!(r.server.party.table.as_ref().unwrap().journal.iter().all(|e| e.plot_id != plot));
    assert_eq!(r.server.party.journal_updates.pending[0].flags, changed::REMOVED);
    assert!(matches!(r.server.party.journal_sent[..], [Sent::Updated { end: true, .. }]));
    r.server.party.journal_sent.clear();
    let bytes = r.server.resman.read("plot", ResType(2017)).unwrap().unwrap();
    let base = C2da::load(&bytes).unwrap().int_entry(3, b"XP").0.unwrap_or(0);
    let xp = |percent: f32| tsl_rules::ftol(base as f64 * percent as f64 + 0.5);
    let (day, time) = r.server.clock.world_time().unwrap();

    assert!(call(&mut r, "AddJournalQuestEntry", &[s("Tutorial_Garage"), Value::Int(-20)]).is_empty());
    assert_eq!(state(&mut r, plot), 20, "the state's absolute value");
    let e = r.server.party.journal.entries.last().unwrap().clone();
    assert_eq!((e.plot.as_deref(), e.date, e.time, e.plot_index, e.name.strref), (Some(plot.as_bytes()), day, time, 3, 132187));
    assert_eq!(r.server.party.journal_xp, [xp(0.05)].into_iter().filter(|&v| v != 0).collect::<Vec<_>>());
    assert_eq!(r.server.party.journal_sent, [Sent::Updated { end: false, name: e.name.clone() }]);
    // The day made the entry (0x8000 over the removal's update), the time and SetState found it.
    let u = &r.server.party.journal_updates.pending;
    assert_eq!(u.len(), 1);
    assert_eq!(u[0].flags & (changed::NEW | changed::TIME | changed::STATE | changed::ENTRY), changed::NEW | changed::TIME | changed::STATE | changed::ENTRY);
    // The table follows.
    let saved = r.server.party.table.as_ref().unwrap().journal.last().unwrap().clone();
    assert_eq!((saved.plot_id.as_str(), saved.state, saved.date, saved.time), (plot, 20, day as i64, time as i64));

    let given = r.server.party.journal_xp.len();
    call(&mut r, "AddJournalQuestEntry", &[s(plot), Value::Int(20)]);
    call(&mut r, "AddJournalQuestEntry", &[s(plot), Value::Int(10)]);
    assert_eq!((state(&mut r, plot), r.server.party.journal_xp.len()), (20, given), "not further on: nothing");
    call(&mut r, "AddJournalQuestEntry", &[s(plot), Value::Int(90)]);
    assert_eq!(state(&mut r, plot), 90);
    assert_eq!(r.server.party.journal_xp.last().copied(), Some(xp(0.1)));
    assert!(r.server.party.journal.entries.last().unwrap().end());
    call(&mut r, "AddJournalQuestEntry", &[s(plot), Value::Int(10), Value::Int(1)]);
    assert_eq!(state(&mut r, plot), 10, "overriding a higher state");

    assert_eq!(call(&mut r, "GetJournalQuestExperience", &[s(plot)]), [Value::Int(0)]);
}


#[test]
fn the_world_journal_deletes() {
    let Some(mut r) = runner() else { return };
    let journal = r.server.party.journal.entries.len();
    // : "cleared" message and the handler's own; the party's quest
    // journal isn't the world journal.
    assert!(call(&mut r, "DeleteJournalWorldAllEntries", &[]).is_empty());
    assert_eq!((r.server.party.journal_world_cleared, r.server.party.journal.entries.len()), (2, journal));
    call(&mut r, "DeleteJournalWorldAllEntries", &[]);
    assert_eq!(r.server.party.journal_world_cleared, 4);
    assert!(r.server.party.journal_sent.is_empty(), "no quest journal message");
    let me = r.server.party.creatures[0];
    for routine in ["DeleteJournalWorldEntry", "DeleteJournalWorldEntryStrref"] {
        assert!(matches!(r.engine_call(routine, &[Value::Int(0)], me), Answer::NotModelled(_)), "{routine}");
    }
}
