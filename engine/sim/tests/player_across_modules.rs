//! The player's creature across module changes.
//!
//! Needs the install (skipped without it); a new game with no save behind it.

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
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

/// The character generation's quick character named "Meetra Surik" (as new_game_session.rs makes it).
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

fn call(r: &mut Runner, name: &str, args: &[Value]) -> Vec<Value> {
    match r.engine_call(name, args, INVALID) {
        Answer::Push(v) => v,
        other => panic!("{name}: {other:?}"),
    }
}

fn int(r: &mut Runner, name: &str, args: &[Value]) -> i32 {
    match call(r, name, args).as_slice() {
        [Value::Int(i)] => *i,
        other => panic!("{name}: {other:?}"),
    }
}

fn player(r: &Runner) -> &tsl_world::Creature {
    let pc = r.server.party.controlled_creature();
    &r.server.area.as_ref().unwrap().creature(ObjectId(pc)).expect("the player is in the area").data
}

fn name(c: &tsl_world::Creature) -> Vec<u8> {
    c.stats.first_name.strings.first().map(|s| s.1.clone()).unwrap_or_default()
}

/// A module change as the viewer makes it (`Server::enter_module_without_save`, then the load's
/// events).
fn change_module(r: &mut Runner, lenient: &mut Lenient, module: &str, start: Option<&[u8]>) {
    r.server.enter_module_without_save(module, start).expect("the party moves");
    r.scripts.clear();
    tsl_sim::load::run_load(r, 0, lenient);
}

/// The prologue's path: the player plays T3-M4 (NPC 8) through three module changes, then
/// SwitchPlayerCharacter(-1) makes the Exile the player again (GAMEINPROGRESS:PC from the first
/// switch, the controlled NPC's creature found through CreateParty's write).
#[test]
fn the_switch_back_after_three_module_changes_makes_the_exile_again() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game(&game, "201TEL");
    let exile = name(player(&r));
    let exile_appearance = player(&r).stats.appearance_type;
    // An item in the Exile's pack (a copy of one a creature of the area wears, made anew), which GAMEINPROGRESS:PC keeps.
    let pc = r.server.party.controlled_creature();
    let item = r.server.area.as_ref().unwrap().things().find_map(|t| match t {
        Thing::Creature(c) if c.data.object.id.0 != pc => c.data.equipment.first().map(|e| e.1.clone()),
        _ => None,
    });
    let mut item = item.expect("a creature of 201TEL wears an item");
    item.object.id = r.server.ids.allocate(false);
    let item_tag = item.object.tag.clone();
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.inventory.push(item);
    }
    let exile_items = (player(&r).equipment.len(), player(&r).inventory.len());
    assert!(exile_items.1 > 0);
    assert_eq!(exile, b"Meetra Surik");

    // 001EBO's a_bet3m4: AddAvailableNPCByTemplate(p_t3m4, 8), SwitchPlayerCharacter(8).
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(8), Value::String("p_t3m4".into())]), 1);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(8)]), 1);
    assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, 8);
    assert_ne!(name(player(&r)), exile, "the player plays T3-M4's creature");
    let droid = (name(player(&r)), player(&r).stats.appearance_type);
    assert!(r.server.party.pc_saved.is_some(), "the first switch wrote GAMEINPROGRESS:PC");

    // 001EBO -> 002EBO -> 001EBO -> 101PER (here 201TEL, 202TEL, 201TEL, 202TEL): the creature
    // is made again from TEMP:pifo at each move.
    for (module, start) in [("202TEL", Some(&b"from_201tel"[..])), ("201TEL", None), ("202TEL", Some(&b"from_201tel"[..]))] {
        change_module(&mut r, &mut lenient, module, start);
        assert_eq!((name(player(&r)), player(&r).stats.appearance_type), droid, "still T3-M4's creature in {module}");
        assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, 8, "stays");
        assert_eq!(r.server.party.creature_of_npc(8), Some(r.server.party.controlled_creature()), "the table names the new player creature as NPC 8's");
    }

    // a_end_001: SwitchPlayerCharacter(-1).
    let before = r.server.party.controlled_creature();
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(-1)]), 1, "the Exile is the player again");
    assert_eq!(r.server.party.table.as_ref().unwrap().controlled_npc, -1);
    assert_ne!(r.server.party.controlled_creature(), before);
    let p = player(&r);
    assert_eq!(name(p), exile, "GAMEINPROGRESS:PC is the Exile's");
    assert_eq!(p.stats.appearance_type, exile_appearance);
    assert_eq!(p.stats.is_pc, 1);
    assert_eq!((p.equipment.len(), p.inventory.len()), exile_items, "the Exile's equipment and pack, as GAMEINPROGRESS:PC kept them");
    assert!(p.inventory.iter().any(|i| i.object.tag == item_tag), "the item in the Exile's pack");
    assert_eq!(r.server.party.npcs, [-1]);
    assert!(
        r.server.party.calls.iter().all(|c| !matches!(c, tsl_sim::party_world::Call::NotModelled(w) if w.contains("SwitchPlayerCharacter"))),
        "{:?}",
        r.server.party.calls
    );
}

/// The outro's a_clear_inv (001EBO: the node's script, `GetFirstItemInInventory(GetFirstPC)`, a DestroyObject of each
/// item and of each worn one) empties the party's inventory the player carries as T3-M4, so the Exile who wakes in
/// 101PER has no mine and no parts: what the party carries comes along a module change (CreateParty's INVENTORY.res).
#[test]
fn the_outros_clear_inventory_empties_the_party_items() {
    let Some(game) = game() else { return };
    let (mut r, mut lenient) = new_game(&game, "001EBO");
    // a_bet3m4's AddAvailableNPCByTemplate(p_t3m4, 8) and SwitchPlayerCharacter(8).
    assert_eq!(int(&mut r, "AddAvailableNPCByTemplate", &[Value::Int(8), Value::String("p_t3m4".into())]), 1);
    assert_eq!(int(&mut r, "SwitchPlayerCharacter", &[Value::Int(8)]), 1);
    let pc = r.server.party.controlled_creature();
    // What T3-M4 collects on the hull: a mine from the missile container, a spike from the cylinder.
    for resref in ["g_i_trapkit004", "g_i_progspike01"] {
        let made = call(&mut r, "CreateItemOnObject", &[Value::String(resref.into()), Value::Object(pc), Value::Int(1)]);
        assert!(matches!(made.as_slice(), [Value::Object(i)] if *i != INVALID), "{resref}: {made:?}");
    }
    assert_eq!(r.server.party.items.len(), 2, "the items are the party's");
    // The lift to the hull and back (001EBO -> 002EBO -> 001EBO): the party's items are made anew in each module.
    change_module(&mut r, &mut lenient, "002EBO", Some(&b"From_001ebo"[..]));
    change_module(&mut r, &mut lenient, "001EBO", Some(&b"From_002ebo"[..]));
    assert_eq!(r.server.party.items.len(), 2, "the items come along");
    // The node's first script has no string parameter (ActionParamStrA empty: the player's), the dialogue sets it so.
    r.server.script_string.clear();
    let ran = r.run_script(b"a_clear_inv", 0x7f00_0000, &mut lenient);
    assert!(matches!(ran, Some(Ok(()))), "{ran:?}");
    // DestroyObject takes effect with the next frames (the events it posts).
    for _ in 0..30 {
        r.frame(33_333, &mut lenient);
    }
    assert!(r.server.party.items.is_empty(), "{} party items left after a_clear_inv", r.server.party.items.len());
}
