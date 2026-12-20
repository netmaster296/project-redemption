//! The workbench's server side on the 301NAR-party save (skipped without the install and the save):
//! what the upgrade lists hold, an item taken aside and put back, and an upgrade session's install
//! remove and cancel with the properties' marker words.

use std::path::PathBuf;

use tsl_items::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_sim::workbench::*;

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

fn party(r: &Runner) -> Vec<u32> {
    r.server.party.creatures.clone()
}

#[test]
fn the_scripts_requests_reach_the_client() {
    let Some(mut r) = runner() else { return };
    let me = r.server.party.controlled_creature();
    let args = [Value::Object(INVALID), Value::Object(me), Value::Int(1), Value::Int(0), Value::String(String::new())];
    assert!(matches!(r.engine_call("ShowUpgradeScreen", &args, me), Answer::Push(v) if v.is_empty()));
    assert!(matches!(r.engine_call("ShowChemicalUpgradeScreen", &[Value::Object(me)], me), Answer::Push(v) if v.is_empty()));
    let opens = take_upgrade_opens(&mut r);
    assert_eq!(opens, vec![UpgradeOpen { item: INVALID, character: me, no_creation: true, no_upgrade: false, background: String::new() }]);
    assert_eq!(take_chemical_opens(&mut r), vec![me]);
    assert!(take_upgrade_opens(&mut r).is_empty());
}

#[test]
fn the_lists_hold_only_items_with_a_category() {
    let Some(r) = runner() else { return };
    let all = listed(&r, &party(&r), 0);
    assert!(!all.is_empty(), "the party carries weapons or armour");
    for l in &all {
        let item = tsl_sim::host::find_item(&r.server, l.item).unwrap();
        let c = category_of(&r, item);
        assert!(c != 0);
        assert!(item.upgrade_level > 0 && item.upgrade_level <= i32::MAX as u32);
        for tab in 1..=4u8 {
            assert_eq!(listed(&r, &party(&r), tab).iter().any(|x| x.item == l.item), c == tab);
        }
    }
    // The worn ones come first (each creature's slots), then the loose.
    let first_loose = all.iter().position(|l| !l.worn()).unwrap_or(all.len());
    assert!(all[first_loose..].iter().all(|l| !l.worn()));
}

#[test]
fn taking_aside_and_putting_back_restores_the_party() {
    let Some(mut r) = runner() else { return };
    let before = (r.server.party.items.len(), r.server.party.creatures.iter().map(|&c| r.creature_of(c).map_or(0, |c| c.data.equipment.len())).sum::<usize>());
    for l in listed(&r, &party(&r), 0).into_iter().take(6) {
        let aside = take_aside(&mut r, l).expect("taken aside");
        assert!(tsl_sim::host::find_item(&r.server, l.item).is_none() || aside.item.stack_size >= 1);
        put_back(&mut r, aside);
    }
    let after = (r.server.party.items.len(), r.server.party.creatures.iter().map(|&c| r.creature_of(c).map_or(0, |c| c.data.equipment.len())).sum::<usize>());
    assert_eq!(before, after, "items and worn pieces are where they were");
}

#[test]
fn a_session_installs_removes_and_cancels() {
    let Some(mut r) = runner() else { return };
    let tables = UpgradeTables::load(&r.server);
    assert!(tables.upgrades.len() > 30 && tables.crystals.len() >= 14);
    // Put the party's first upgradable melee/ranged weapon on the bench and give the party an upgrade of its type.
    let Some(target) = listed(&r, &party(&r), 0).into_iter().find(|l| matches!(category_of(&r, tsl_sim::host::find_item(&r.server, l.item).unwrap()), 2 | 3)) else {
        eprintln!("no ranged or melee weapon in the party; skipped");
        return;
    };
    let me = r.server.party.controlled_creature();
    let item_before = tsl_sim::host::find_item(&r.server, target.item).unwrap().clone();
    let aside = take_aside(&mut r, target).unwrap();
    let mut s = Session::open(&mut r, aside.item.clone(), &tables).unwrap();
    let cat = s.category;
    let (row, up) = tables.upgrades.iter().enumerate().find(|(_, u)| tsl_items::upgrade::list_type(cat, 0) == Some(u.upgrade_type)).unwrap();
    // CreateItemOnObject puts the upgrade in the repository.
    let made = r.engine_call("CreateItemOnObject", &[Value::String(String::from_utf8_lossy(&up.template).into_owned()), Value::Object(me), Value::Int(1), Value::Int(0)], me);
    let Answer::Push(v) = made else { panic!("{made:?}") };
    let Value::Object(upgrade_id) = v[0] else { panic!() };
    let cands = s.candidates(&r, 0, &tables);
    assert_eq!(cands[0], Candidate { item: INVALID, row: -1, disabled: false });
    let c = cands.iter().find(|c| c.row == row as i32).expect("the upgrade is offered");
    let props_before = s.item.properties[1].len();
    let upgrade_props = tsl_sim::host::find_item(&r.server, upgrade_id).unwrap().properties[1].len();
    assert!(s.choose(&mut r, 0, c, &tables));
    assert_eq!(s.item.properties[1].len(), props_before + upgrade_props);
    assert!(s.item.properties[1][props_before..].iter().all(|p| p.prop_upgrade == 1));
    assert_eq!(s.item.upgrade_slots[0], row as u32);
    assert!(!r.server.party.items.iter().any(|i| i.object.id.0 == upgrade_id), "the upgrade left the repository");
    // Choosing "none" takes it out again and gives it back.
    assert!(s.choose(&mut r, 0, &Candidate { item: INVALID, row: -1, disabled: false }, &tables));
    assert_eq!(s.item.properties[1].len(), props_before);
    assert_eq!(s.item.upgrade_slots[0], u32::MAX);
    assert!(r.server.party.items.iter().any(|i| i.object.id.0 == upgrade_id));
    // Install again and cancel: the repository holds the upgrade, the item is the pristine copy.
    let c = s.candidates(&r, 0, &tables).into_iter().find(|c| c.row == row as i32).unwrap();
    assert!(s.choose(&mut r, 0, &c, &tables));
    let restored = s.cancel(&mut r);
    assert!(r.server.party.items.iter().any(|i| i.object.id.0 == upgrade_id));
    assert_eq!(restored.properties, item_before.properties);
    assert_eq!(restored.upgrade_slots, item_before.upgrade_slots);
    let mut aside = aside;
    aside.item = restored;
    put_back(&mut r, aside);
}

#[test]
fn an_item_of_upgrade_level_zero_has_no_category() {
    let Some(mut r) = runner() else { return };
    let all = listed(&r, &party(&r), 0);
    let Some(l) = all.first() else { return };
    let mut item = tsl_sim::host::find_item(&r.server, l.item).unwrap().clone();
    assert!(category_of(&r, &item) != 0);
    item.upgrade_level = 0;
    assert_eq!(category_of(&r, &item), 0);
    let _ = &mut r;
}
