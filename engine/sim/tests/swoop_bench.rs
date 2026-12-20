use std::path::PathBuf;

use tsl_items::INVALID;
use tsl_sim::script::{Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::swoop_bench::*;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR-party");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR-party test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some(r)
}

fn count(r: &Runner, tag: &[u8]) -> usize {
    r.server.party.items.iter().filter(|i| i.object.tag.eq_ignore_ascii_case(tag)).map(|i| i.stack_size.max(1) as usize).sum()
}

/// The install has no UTI for swoopupgrade.2da's templates (TSL never shipped the upgrades), so the rows are
/// made over items the party holds: the 2DA's shape (a base row without a level, then rows of groups 0 and 1)
/// with two of the party's own tags as templates.
fn tables_over_the_party(r: &Runner) -> (Tables, Vec<u8>, Vec<u8>) {
    let mut tags: Vec<Vec<u8>> = Vec::new();
    for i in &r.server.party.items {
        if !tags.iter().any(|t| t.eq_ignore_ascii_case(&i.object.tag)) {
            tags.push(i.object.tag.clone());
        }
    }
    assert!(tags.len() >= 2, "the party holds two kinds of item");
    let row = |group, template: &[u8], level| Row { group, template: template.to_vec(), level, desc_strref: 0 };
    let t = Tables { rows: vec![row(0, b"g_a_class8001", 0), row(0, &tags[0], 1), row(1, &tags[1], 1), row(2, b"s_f_reinforce", 1)] };
    (t, tags[0].clone(), tags[1].clone())
}

#[test]
fn swoopupgrade_2da_has_the_rows_the_bench_reads() {
    let Some(r) = runner() else { return };
    let t = Tables::load(&r.server);
    assert_eq!(t.rows.len(), 13);
    assert_eq!((t.rows[0].level, t.rows[0].group), (0, 0));
    assert_eq!((t.rows[1].template.as_slice(), t.rows[1].group, t.rows[1].level, t.rows[1].desc_strref), (&b"s_e_rlift"[..], 0, 1, 48570));
    assert_eq!((t.rows[5].template.as_slice(), t.rows[5].group), (&b"s_a_sorosub"[..], 1));
    assert_eq!((t.rows[12].template.as_slice(), t.rows[12].group), (&b"s_f_experiment"[..], 2));
    assert_eq!(t.row_of(b"S_F_BONDED"), 10);
}

#[test]
fn the_session_installs_puts_back_assembles_and_cancels() {
    let Some(mut r) = runner() else { return };
    let (t, engine, _accel) = tables_over_the_party(&r);
    let s = Session::open(&mut r, &t);
    // Nothing is fitted (the save's words are 0); a slot is bright when the party holds its group's last row's item,
    // dim when not, and the GUI's own (bright) when no row of its group says.
    assert!(s.items.iter().all(Option::is_none) && s.installed == [0; 3]);
    assert_eq!(s.alpha, [1.0, 1.0, 0.25]);
    assert_eq!(s.rows, [1, 2, 3], "virtual method leaves each slot's last row of its group");
    assert_eq!(s.tags[0], engine.to_ascii_lowercase(), "and its template, lower case");
    // The engine slot offers none and the held item of row 1.
    let list = s.candidates(&r, 0, &t);
    assert_eq!(list.iter().map(|c| c.row).collect::<Vec<_>>(), [-1, 1]);
    assert_eq!(list[0].item, INVALID);

    // Install it: it leaves the repository and the slot's row is the one its tag names.
    let mut s = s;
    let before = count(&r, &engine);
    assert!(s.choose(&mut r, 0, &list[1], &t));
    assert_eq!(count(&r, &engine), before - 1);
    assert_eq!((s.installed[0], s.rows[0]), (1, 1));
    assert_eq!(s.items[0].as_ref().map(|i| i.object.tag.clone()), Some(engine.clone()));
    // Its own entry changes nothing; the list now holds none and it.
    let list = s.candidates(&r, 0, &t);
    assert_eq!(list.iter().map(|c| c.row).collect::<Vec<_>>(), [-1, -1]);
    assert!(!s.choose(&mut r, 0, &list[1], &t));
    // "None" puts it back and leaves the fitted row alone.
    assert!(s.choose(&mut r, 0, &list[0], &t));
    assert_eq!(count(&r, &engine), before);
    assert_eq!(s.installed[0], 1, "the engine doesn't clear it");
    assert!(s.items[0].is_none());

    // Install again and back out: the repository is as it was and the slot forgets the item.
    let list = s.candidates(&r, 0, &t);
    assert!(s.choose(&mut r, 0, &list[1], &t));
    assert_eq!(count(&r, &engine), before - 1);
    s.cancel(&mut r);
    assert_eq!(count(&r, &engine), before);

    // Install and assemble: the party table's word is the row, only non-zero rows are written.
    let mut s = Session::open(&mut r, &t);
    let list = s.candidates(&r, 1, &t);
    let pick = list.iter().find(|c| c.row == 2).expect("the held item of row 2").clone();
    assert!(s.choose(&mut r, 1, &pick, &t));
    s.assemble(&mut r);
    if let Some(table) = r.server.party.table.as_ref() {
        assert_eq!(table.swoop_times[1], 2);
        assert_eq!(table.swoop_times[0], 0);
    }
}
