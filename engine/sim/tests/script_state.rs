use std::path::PathBuf;

use tsl_formats::save::Save;
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::script::{Answer, ENGINE_LOCATION, Engine, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::{ObjectId, Rules as _};

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner_for(name: &str) -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(name);
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or {name} test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some((r, lenient))
}

fn call(r: &mut Runner, name: &str, args: &[Value], me: u32) -> Vec<Value> {
    match r.engine_call(name, args, me) {
        Answer::Push(values) => values,
        other => panic!("{name}: {other:?}"),
    }
}

fn int_of(v: Vec<Value>) -> i32 {
    match v.as_slice() {
        [Value::Int(i)] => *i,
        other => panic!("{other:?}"),
    }
}

fn create(r: &mut Runner, resref: &str, target: u32, stack: i32) -> u32 {
    match call(r, "CreateItemOnObject", &[Value::String(resref.into()), Value::Object(target), Value::Int(stack), Value::Int(0)], target).as_slice() {
        [Value::Object(o)] => *o,
        other => panic!("CreateItemOnObject: {other:?}"),
    }
}

fn placeable(r: &Runner, tag: &[u8]) -> u32 {
    r.server
        .area
        .as_ref()
        .unwrap()
        .things()
        .find_map(|t| match t {
            Thing::Placeable(p) if p.object.tag.eq_ignore_ascii_case(tag) => Some(p.object.id.0),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no placeable {}", String::from_utf8_lossy(tag)))
}

/// A creature of the area outside the party, not a player character.
fn bystander(r: &Runner) -> u32 {
    r.server
        .area
        .as_ref()
        .unwrap()
        .things()
        .find_map(|t| match t {
            Thing::Creature(c) if c.data.party_member == 0 && c.data.stats.is_pc == 0 && !r.server.party.creatures.contains(&c.data.object.id.0) => Some(c.data.object.id.0),
            _ => None,
        })
        .expect("a creature outside the party")
}

fn purse(r: &Runner) -> i64 {
    r.server.party.table.as_ref().unwrap().credits
}

fn gold(r: &Runner, id: u32) -> u32 {
    r.creature_of(id).unwrap().data.gold
}

fn inventory(r: &Runner, holder: u32) -> Vec<(u32, u32)> {
    match r.server.area.as_ref().unwrap().get(ObjectId(holder)).unwrap() {
        Thing::Placeable(p) => p.inventory.iter().map(|i| (i.object.id.0, i.stack_size)).collect(),
        _ => panic!("no inventory"),
    }
}

const MEDPAC: &str = "g_i_medeqpmnt01";
const CREDITS: &str = "g_i_credits014";

#[test]
fn gold_is_the_party_purse_for_a_party_member_and_the_creatures_own_otherwise() {
    let Some((mut r, _)) = runner_for("201TEL") else { return };
    let pc = r.server.party.creatures[0];
    let table = Save::open(&env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("201TEL")).unwrap().party.unwrap();
    // The save's PT_GOLD, whichever party member asks.
    assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(pc)], pc)) as i64, table.credits);
    for &member in &r.server.party.creatures.clone() {
        assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(member)], pc)) as i64, table.credits);
    }
    let other = bystander(&r);
    r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(other)).map(|t| match t {
        Thing::Creature(c) => c.data.gold = 321,
        _ => panic!(),
    });
    assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(other)], pc)), 321);
    // The recording's calls: GetGold(OBJECT_INVALID) is 0; so is the gold of anything that is
    // neither a creature nor a placeable with credits (a door, an item, the area).
    assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(INVALID)], pc)), 0);
    let area = r.server.area_id();
    assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(area)], pc)), 0);
}

#[test]
fn a_placeables_gold_is_its_first_credits_items_stack() {
    let Some((mut r, _)) = runner_for("201TEL") else { return };
    let locker = placeable(&r, b"ith_locker");
    assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(locker)], locker)), 0);
    // CreateItemOnObject keeps credits on a placeable: the stack is the gold.
    let item = create(&mut r, CREDITS, locker, 120);
    assert_ne!(item, INVALID);
    assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(locker)], locker)), 120);
    assert_eq!(int_of(call(&mut r, "GetItemStackSize", &[Value::Object(item)], locker)), 120);
    // A medpac in front doesn't count: the first CREDITS item (ItemType 0x17) does.
    create(&mut r, MEDPAC, locker, 4);
    assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(locker)], locker)), 120);
}

#[test]
fn stack_sizes_read_and_clamp() {
    let Some((mut r, _)) = runner_for("201TEL") else { return };
    let locker = placeable(&r, b"ith_locker");
    let item = create(&mut r, MEDPAC, locker, 3);
    assert_eq!(int_of(call(&mut r, "GetNumStackedItems", &[Value::Object(item)], locker)), 3);
    assert_eq!(int_of(call(&mut r, "GetItemStackSize", &[Value::Object(item)], locker)), 3);
    for none in [INVALID, locker, 0x0eee_eeee] {
        assert_eq!(int_of(call(&mut r, "GetNumStackedItems", &[Value::Object(none)], locker)), -1);
        assert_eq!(int_of(call(&mut r, "GetItemStackSize", &[Value::Object(none)], locker)), 0);
    }
    // The limit is baseitems.2da's Stacking for the item's base item.
    let base = tsl_sim::host::find_item(&r.server, item).unwrap().base_item;
    let limit = r.server.rules.int(tsl_world::rules::Table::BaseItems, base as i32, "stacking").and_then(|(v, found)| v.filter(|_| found)).unwrap();
    assert!(limit > 3 && limit < 1000, "the medpac stacks to {limit}");
    let size = |r: &mut Runner| int_of(call(r, "GetItemStackSize", &[Value::Object(item)], locker));
    call(&mut r, "SetItemStackSize", &[Value::Object(item), Value::Int(limit + 50)], locker);
    assert_eq!(size(&mut r), limit);
    call(&mut r, "SetItemStackSize", &[Value::Object(item), Value::Int(limit - 1)], locker);
    assert_eq!(size(&mut r), limit - 1);
    for low in [0, -7] {
        call(&mut r, "SetItemStackSize", &[Value::Object(item), Value::Int(low)], locker);
        assert_eq!(size(&mut r), 1, "a stack is at least one");
    }
    // Nothing happens for an id that is no item.
    call(&mut r, "SetItemStackSize", &[Value::Object(locker), Value::Int(9)], locker);
    assert_eq!(inventory(&r, locker)[0], (item, 1));
}

#[test]
fn giving_gold_goes_to_the_purse_of_a_party_member_and_the_purse_of_anyone_else() {
    let Some((mut r, _)) = runner_for("201TEL") else { return };
    let pc = r.server.party.creatures[0];
    let other = bystander(&r);
    let (purse0, other0) = (purse(&r), gold(&r, other));
    call(&mut r, "GiveGoldToCreature", &[Value::Object(pc), Value::Int(250)], pc);
    assert_eq!(purse(&r), purse0 + 250);
    call(&mut r, "GiveGoldToCreature", &[Value::Object(other), Value::Int(40)], pc);
    assert_eq!((gold(&r, other), purse(&r)), (other0 + 40, purse0 + 250));
    // Less than 1 gives nothing; neither does what isn't a creature (a placeable, nobody).
    let locker = placeable(&r, b"ith_locker");
    for (who, n) in [(other, 0), (other, -5), (locker, 10), (INVALID, 10)] {
        call(&mut r, "GiveGoldToCreature", &[Value::Object(who), Value::Int(n)], pc);
    }
    assert_eq!((gold(&r, other), purse(&r)), (other0 + 40, purse0 + 250));
    assert!(inventory(&r, locker).iter().all(|i| i.1 != 10));
    // The purse stops at 999,999,999 (CSWSCreature::AddGold).
    call(&mut r, "GiveGoldToCreature", &[Value::Object(pc), Value::Int(999_999_999)], pc);
    assert_eq!(purse(&r), 999_999_999);
}

#[test]
fn taking_gold_moves_what_the_creature_has_to_the_caller_unless_destroyed() {
    let Some((mut r, _)) = runner_for("201TEL") else { return };
    let pc = r.server.party.creatures[0];
    let other = bystander(&r);
    r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(other)).map(|t| match t {
        Thing::Creature(c) => c.data.gold = 100,
        _ => panic!(),
    });
    let purse0 = purse(&r);
    // The caller is a creature: the player's 30 become its own.
    call(&mut r, "TakeGoldFromCreature", &[Value::Int(30), Value::Object(pc), Value::Int(0)], other);
    assert_eq!((purse(&r), gold(&r, other)), (purse0 - 30, 130));
    // Destroyed: taken and gone.
    call(&mut r, "TakeGoldFromCreature", &[Value::Int(5), Value::Object(pc), Value::Int(1)], other);
    assert_eq!((purse(&r), gold(&r, other)), (purse0 - 35, 130));
    // More than the creature has: all of it; the purse can't go below 0.
    call(&mut r, "TakeGoldFromCreature", &[Value::Int(1_000_000_000), Value::Object(other), Value::Int(0)], pc);
    assert_eq!((gold(&r, other), purse(&r)), (0, purse0 - 35 + 130));
    // The recording's calls: nothing taken for an amount of 0, an object that isn't a creature
    // (TakeGoldFromCreature(0, OBJECT_INVALID, TRUE)), or a caller that isn't an object.
    let before = (gold(&r, other), purse(&r));
    call(&mut r, "TakeGoldFromCreature", &[Value::Int(0), Value::Object(pc), Value::Int(1)], other);
    call(&mut r, "TakeGoldFromCreature", &[Value::Int(5), Value::Object(INVALID), Value::Int(1)], other);
    call(&mut r, "TakeGoldFromCreature", &[Value::Int(5), Value::Object(pc), Value::Int(0)], INVALID);
    assert_eq!((gold(&r, other), purse(&r)), before);
}

#[test]
fn a_placeable_that_takes_gold_keeps_it_as_a_new_credits_item() {
    let Some((mut r, _)) = runner_for("201TEL") else { return };
    let pc = r.server.party.creatures[0];
    let locker = placeable(&r, b"ith_locker");
    let (purse0, first) = (purse(&r), r.server.ids.next_object[0]);
    let before = inventory(&r, locker);
    call(&mut r, "TakeGoldFromCreature", &[Value::Int(75), Value::Object(pc), Value::Int(0)], locker);
    assert_eq!(purse(&r), purse0 - 75);
    // A new item (the id after the last one made), stacked to the amount, first in the list.
    let after = inventory(&r, locker);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after[0], (first, 75));
    assert_eq!(r.server.ids.next_object[0], first + 1);
    assert_eq!(int_of(call(&mut r, "GetGold", &[Value::Object(locker)], locker)), 75);
    // The stack isn't cut to the base item's limit.
    call(&mut r, "TakeGoldFromCreature", &[Value::Int(1_000), Value::Object(pc), Value::Int(1)], locker);
    assert_eq!(purse(&r), purse0 - 75 - 1_000);
}

#[test]
fn the_return_button_keeps_what_the_script_set() {
    let Some((mut r, _)) = runner_for("201TEL") else { return };
    // The recorded call (75 times): SetReturnStrref(0, 38550, 0).
    call(&mut r, "SetReturnStrref", &[Value::Int(0), Value::Int(38550), Value::Int(0)], INVALID);
    assert_eq!(r.server.return_strref, [0, 38550, 0]);
    call(&mut r, "SetReturnStrref", &[Value::Int(1), Value::Int(-1), Value::Int(5)], INVALID);
    assert_eq!(r.server.return_strref, [1, -1, 5]);
    // A call compiled with two arguments leaves 0 for the third ( pops it only for
    // argc 3).
    call(&mut r, "SetReturnStrref", &[Value::Int(1), Value::Int(1234)], INVALID);
    assert_eq!(r.server.return_strref, [1, 1234, 0]);
    assert!(call(&mut r, "ResetDialogState", &[], INVALID).is_empty());
}

#[test]
fn a_replay_doesnt_know_the_parameters_a_conversation_set() {
    let Some((mut r, _)) = runner_for("201TEL") else { return };
    let n = |r: &mut Runner| r.engine_call("GetScriptParameter", &[Value::Int(1)], INVALID);
    let s = |r: &mut Runner| r.engine_call("GetScriptStringParameter", &[], INVALID);
    // A game that has run no conversation: the VM's parameters are 0 and "".
    assert!(matches!(n(&mut r), Answer::Push(v) if v == [Value::Int(0)]));
    r.server.script_params_unknown = true;
    assert!(matches!(n(&mut r), Answer::NotModelled(_)));
    assert!(matches!(s(&mut r), Answer::NotModelled(_)));
    // What the simulation's own dialogue set is known.
    r.server.script_params = [4, 0, 0, 9, 0];
    r.server.script_string = b"101per2b".to_vec();
    assert!(matches!(n(&mut r), Answer::Push(v) if v == [Value::Int(4)]));
    assert!(matches!(s(&mut r), Answer::Push(v) if v == [Value::String("101per2b".into())]));
    // An index outside 1..=5 is 0.
    for index in [0, 6, -1] {
        assert!(matches!(r.engine_call("GetScriptParameter", &[Value::Int(index)], INVALID), Answer::Push(v) if v == [Value::Int(0)]));
    }
    assert!(matches!(r.engine_call("GetScriptParameter", &[Value::Int(4)], INVALID), Answer::Push(v) if v == [Value::Int(9)]));
}

#[test]
fn location_globals_are_the_saves_and_what_scripts_set() {
    let Some((mut r, _)) = runner_for("001EBO") else { return };
    let saved = Save::open(&env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("001EBO")).unwrap().globals.unwrap();
    assert!(!saved.locations.is_empty(), "the save names its location globals");
    let location = |r: &mut Runner, name: &str| -> ([f32; 3], [f32; 3]) {
        match call(r, "GetGlobalLocation", &[Value::String(name.into())], INVALID).as_slice() {
            [Value::Engine(ENGINE_LOCATION, h)] => match r.engine_value(*h) {
                Some(Engine::Location { position, orientation }) => (*position, *orientation),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    };
    // Each one the save holds (the game's ReadTableWithCatalogue put them in the slot of their
    // catalogue index), in either case.
    let bits = |v: ([f32; 3], [f32; 3])| [v.0, v.1].concat().iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    for (name, at) in &saved.locations {
        let want: Vec<u32> = [at.position, at.facing].concat().iter().map(|f| f.to_bits()).collect();
        assert_eq!(bits(location(&mut r, name)), want, "{name}");
        assert_eq!(bits(location(&mut r, &name.to_ascii_uppercase())), want, "{name} in capitals");
    }
    // A missing global and one of another kind: the constructor's zeros (CScriptLocation).
    assert_eq!(location(&mut r, "NoSuchLocationGlobal"), ([0.0; 3], [0.0; 3]));
    let number = saved.numbers.first().expect("a number global").0.clone();
    assert_eq!(location(&mut r, &number), ([0.0; 3], [0.0; 3]));
    // SetGlobalLocation writes the slot whole; the others stay.
    let name = saved.locations[0].0.clone();
    let others: Vec<_> = saved.locations.iter().skip(1).map(|(n, _)| (n.clone(), bits(location(&mut r, n)))).collect();
    let h = r.new_engine(Engine::Location { position: [1.5, -2.0, 0.25], orientation: [0.0, 1.0, 0.0] });
    call(&mut r, "SetGlobalLocation", &[Value::String(name.clone()), Value::Engine(ENGINE_LOCATION, h)], INVALID);
    assert_eq!(location(&mut r, &name), ([1.5, -2.0, 0.25], [0.0, 1.0, 0.0]));
    for (n, b) in others {
        assert_eq!(bits(location(&mut r, &n)), b, "{n} is untouched");
    }
    // A missing global or another kind is only logged: nothing is written.
    call(&mut r, "SetGlobalLocation", &[Value::String("NoSuchLocationGlobal".into()), Value::Engine(ENGINE_LOCATION, h)], INVALID);
    call(&mut r, "SetGlobalLocation", &[Value::String(number.clone()), Value::Engine(ENGINE_LOCATION, h)], INVALID);
    let n = r.server.globals.get(number.as_bytes(), tsl_nwscript::commands::globals::Kind::Number);
    assert_eq!(n, i32::from(saved.number(&number).unwrap()));
}
