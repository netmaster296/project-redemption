use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::events::{Data, script_event};
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    runner_for("201TEL")
}

/// A test save loaded and its load's events run (the 201TEL save has no items in the party's
/// inventory; 001EBO has 317).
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

fn create(r: &mut Runner, resref: &str, target: u32, stack: i32, hide: i32) -> u32 {
    match call(r, "CreateItemOnObject", &[Value::String(resref.into()), Value::Object(target), Value::Int(stack), Value::Int(hide)], target).as_slice() {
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

fn inventory_ids(r: &Runner, holder: u32) -> Vec<u32> {
    match r.server.area.as_ref().unwrap().get(ObjectId(holder)).unwrap() {
        Thing::Placeable(p) => p.inventory.iter().map(|i| i.object.id.0).collect(),
        Thing::Creature(c) => c.data.inventory.iter().map(|i| i.object.id.0).collect(),
        _ => panic!("no inventory"),
    }
}

fn next_id(r: &Runner) -> u32 {
    r.server.ids.next_object[0]
}

/// The module's acquire events still queued: (caller, objects).
fn queued_acquires(r: &Runner) -> Vec<(u32, Vec<u32>)> {
    r.server
        .events
        .events
        .iter()
        .filter_map(|e| match &e.data {
            Data::Script(s) if s.kind == script_event::ACQUIRE_ITEM => Some((e.caller, s.objects.clone())),
            _ => None,
        })
        .collect()
}

const MEDPAC: &str = "g_i_medeqpmnt01";

#[test]
fn a_container_takes_new_items_with_the_counters_ids() {
    let Some((mut r, _)) = runner() else { return };
    let locker = placeable(&r, b"ith_locker");
    let before = inventory_ids(&r, locker);
    let first = next_id(&r);
    let a = create(&mut r, MEDPAC, locker, 3, 0);
    assert_eq!(a, first, "the next object id");
    assert_eq!(next_id(&r), first + 1);
    // The newest item is first in a container's list, with its stack and possessor; the
    // template's tag is in the module's table.
    let mut expected = vec![a];
    expected.extend(&before);
    assert_eq!(inventory_ids(&r, locker), expected);
    let Some(Thing::Placeable(p)) = r.server.area.as_ref().unwrap().get(ObjectId(locker)) else { panic!() };
    let item = &p.inventory[0];
    assert_eq!((item.stack_size, item.possessor), (3, ObjectId(locker)));
    assert_eq!(item.flags & 0x80, 0x80, "a new item");
    assert_eq!(call(&mut r, "GetObjectByTag", &[Value::String(MEDPAC.into()), Value::Int(0)], locker).len(), 1);
    // A new item in a container has no previous holder: no event.
    assert!(queued_acquires(&r).is_empty());
    // The same item stacks: the answer is the stack, the new item used an id and is gone.
    let b = create(&mut r, MEDPAC, locker, 2, 0);
    assert_eq!(b, a);
    assert_eq!(next_id(&r), first + 2);
    let Some(Thing::Placeable(p)) = r.server.area.as_ref().unwrap().get(ObjectId(locker)) else { panic!() };
    assert_eq!(p.inventory[0].stack_size, 5);
    assert_eq!(p.inventory.len(), before.len() + 1);
    // GetFirstItemInInventory walks it newest first.
    let first_item = call(&mut r, "GetFirstItemInInventory", &[Value::Object(locker)], locker);
    assert_eq!(first_item, [Value::Object(a)]);
    // The merge is SetPossessor's same-possessor branch twice (AddItem's, then AcquireItem's):
    // the module hears (item, container) each time.
    assert_eq!(queued_acquires(&r), [(a, vec![a, locker]), (a, vec![a, locker])]);
}

#[test]
fn ids_are_used_by_what_isnt_kept() {
    let Some((mut r, _)) = runner() else { return };
    let locker = placeable(&r, b"ith_locker");
    let first = next_id(&r);
    // No such target: nothing is made and no id taken.
    assert_eq!(create(&mut r, MEDPAC, 0x0eee_eeee, 1, 0), INVALID);
    assert_eq!(next_id(&r), first);
    // No such template: an id used, nothing answered.
    assert_eq!(create(&mut r, "no_such_item_zz", locker, 1, 0), INVALID);
    assert_eq!(next_id(&r), first + 1);
    // A stack under 1: made, deleted.
    assert_eq!(create(&mut r, MEDPAC, locker, 0, 0), INVALID);
    assert_eq!(next_id(&r), first + 2);
    // The stack is capped by the base item (the medpac stacks to 20 or so, never past it).
    let id = create(&mut r, MEDPAC, locker, 30_000, 0);
    let Some(Thing::Placeable(p)) = r.server.area.as_ref().unwrap().get(ObjectId(locker)) else { panic!() };
    let item = p.inventory.iter().find(|i| i.object.id.0 == id).unwrap();
    assert!(item.stack_size >= 1 && item.stack_size < 30_000, "capped: {}", item.stack_size);
    // A door isn't a target: the item is made and deleted.
    let door = r.server.area.as_ref().unwrap().things().find_map(|t| matches!(t, Thing::Door(_)).then(|| t.object().id.0));
    if let Some(door) = door {
        let before = next_id(&r);
        assert_eq!(create(&mut r, MEDPAC, door, 1, 0), INVALID);
        assert_eq!(next_id(&r), before + 1);
    }
}

#[test]
fn a_creature_takes_credits_into_its_purse_and_other_items_at_the_front() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let creature = r
        .server
        .area
        .as_ref()
        .unwrap()
        .things()
        .find_map(|t| match t {
            Thing::Creature(c) if c.data.party_member == 0 && !r.server.party.creatures.contains(&c.data.object.id.0) => Some(c.data.object.id.0),
            _ => None,
        })
        .expect("a creature that isn't in the party");
    let before = inventory_ids(&r, creature);
    let gold = r.creature_of(creature).unwrap().data.gold;
    let first = next_id(&r);
    // Credits are counted, not kept: INVALID, the purse up, the id used.
    assert_eq!(create(&mut r, "g_i_credits014", creature, 120, 0), INVALID);
    assert_eq!(r.creature_of(creature).unwrap().data.gold, gold + 120);
    assert_eq!(next_id(&r), first + 1);
    assert_eq!(inventory_ids(&r, creature), before);
    // A medpac goes first in the list and the module hears of it (event 0x13: item, creature).
    let a = create(&mut r, MEDPAC, creature, 1, 0);
    assert_eq!(a, first + 1);
    assert_eq!(inventory_ids(&r, creature)[0], a);
    assert_eq!(queued_acquires(&r), [(a, vec![a, creature])]);
    // The module's records follow when the event is delivered.
    r.frame(33_333, &mut lenient);
    assert_eq!(call(&mut r, "GetModuleItemAcquired", &[], 0), [Value::Object(a)]);
    assert_eq!(call(&mut r, "GetModuleItemAcquiredFrom", &[], 0), [Value::Object(creature)]);
    // Stacking merges and sends the event twice (AddItem's, then AcquireItem's).
    let b = create(&mut r, MEDPAC, creature, 1, 0);
    assert_eq!(b, a);
    assert_eq!(queued_acquires(&r).len(), 2);
}

#[test]
fn the_player_acquires_into_the_sorted_party_inventory() {
    let Some((mut r, _)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let before: Vec<u32> = r.server.party.items.iter().map(|i| i.object.id.0).collect();
    let credits = r.server.party.table.as_ref().map(|t| t.credits);
    let first = next_id(&r);
    assert_eq!(create(&mut r, "g_i_credits014", pc, 250, 0), INVALID);
    assert_eq!(r.server.party.table.as_ref().map(|t| t.credits), credits.map(|c| c + 250), "the party's purse");
    let a = create(&mut r, MEDPAC, pc, 1, 0);
    assert_eq!(a, first + 1);
    let now: Vec<u32> = r.server.party.items.iter().map(|i| i.object.id.0).collect();
    assert_eq!(now.len(), before.len() + 1);
    // Sorted by base item id (then name): the new item sits among the others of its base
    // item or before the first with a larger one; every other item kept its relative order.
    let at = now.iter().position(|&i| i == a).unwrap();
    let without: Vec<u32> = now.iter().copied().filter(|&i| i != a).collect();
    assert_eq!(without, before);
    let base = |id: u32| r.server.party.items.iter().find(|i| i.object.id.0 == id).unwrap().base_item;
    if at > 0 {
        assert!(base(now[at - 1]) <= base(a));
    }
    if at + 1 < now.len() {
        assert!(base(a) <= base(now[at + 1]));
    }
    let item = &r.server.party.items[at];
    assert_eq!(item.possessor, ObjectId(pc));
    // The player's own character: droppable and pickpocketable.
    assert_eq!(item.flags & 0x18, 0x18);
}

fn save_dir() -> PathBuf {
    env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("001EBO")
}

#[test]
fn destroying_the_players_items_empties_the_party_inventory_and_stays_empty_in_the_next_module() {
    let Some((mut r, mut lenient)) = runner_for("001EBO") else { return };
    let pc = r.server.party.creatures[0];
    let all: Vec<u32> = r.server.party.items.iter().map(|i| i.object.id.0).collect();
    assert!(all.len() > 3, "the save's inventory");
    // Three DestroyObject calls (as a_hatchopen makes for each of its 317): events due now.
    for &item in &all[..3] {
        call(&mut r, "DestroyObject", &[Value::Object(item), Value::Float(0.0), Value::Int(0), Value::Float(0.0), Value::Int(0)], pc);
    }
    assert_eq!(r.server.party.items.len(), all.len(), "the event hasn't run yet");
    r.frame(33_333, &mut lenient);
    let left: Vec<u32> = r.server.party.items.iter().map(|i| i.object.id.0).collect();
    assert_eq!(left, all[3..], "out of the list, the others in their order");
    // The module heard of each loss: GetModuleItemLost is the last item.
    assert_eq!(call(&mut r, "GetModuleItemLost", &[], 0), [Value::Object(all[2])]);
    assert_eq!(call(&mut r, "GetFirstItemInInventory", &[Value::Object(pc)], pc), [Value::Object(all[3])]);
    // The rest, then into another module: no items come along, and the party's ids start where
    // the module's counter says (no item took any).
    for &item in &all[3..] {
        call(&mut r, "DestroyObject", &[Value::Object(item)], pc);
    }
    r.frame(33_333, &mut lenient);
    assert!(r.server.party.items.is_empty());
    r.server.enter_module(&save_dir(), "101PER").unwrap();
    assert!(r.server.party.items.is_empty(), "nothing in the inventory, nothing made");
}

#[test]
fn the_inventory_comes_along_to_the_next_module_made_anew() {
    let Some((mut r, _)) = runner_for("001EBO") else { return };
    let before: Vec<(Vec<u8>, u32)> = r.server.party.items.iter().map(|i| (i.object.tag.clone(), i.stack_size)).collect();
    let old_ids: Vec<u32> = r.server.party.items.iter().map(|i| i.object.id.0).collect();
    r.server.enter_module(&save_dir(), "101PER").unwrap();
    let after: Vec<(Vec<u8>, u32)> = r.server.party.items.iter().map(|i| (i.object.tag.clone(), i.stack_size)).collect();
    assert_eq!(before, after, "the same items in the same order");
    // New ids, in list order, from the new module's counter after the party's creatures.
    let ids: Vec<u32> = r.server.party.items.iter().map(|i| i.object.id.0).collect();
    assert!(ids.windows(2).all(|w| w[1] == w[0] + 1), "in order");
    assert_ne!(ids, old_ids);
    let last_creature = r.server.party.creatures.iter().copied().filter(|&c| c < 0x7f00_0000).max().unwrap_or(0);
    assert!(ids[0] > last_creature, "after the members: {:#x} vs {last_creature:#x}", ids[0]);
}

#[test]
fn giving_an_item_moves_it_from_the_party_to_a_creature_and_back() {
    let Some((mut r, mut lenient)) = runner_for("001EBO") else { return };
    let pc = r.server.party.creatures[0];
    let creature = r
        .server
        .area
        .as_ref()
        .unwrap()
        .things()
        .find_map(|t| match t {
            Thing::Creature(c) if !r.server.party.creatures.contains(&c.data.object.id.0) => Some(c.data.object.id.0),
            _ => None,
        })
        .expect("a creature outside the party");
    let first = r.server.party.items[0].object.id.0;
    let count = r.server.party.items.len();
    call(&mut r, "GiveItem", &[Value::Object(first), Value::Object(creature)], pc);
    assert_eq!(r.server.party.items.len(), count - 1, "out of the party's inventory");
    assert_eq!(inventory_ids(&r, creature)[0], first, "at the front of the creature's list");
    // The module heard: the player lost it, the creature acquired it.
    r.frame(33_333, &mut lenient);
    assert_eq!(call(&mut r, "GetModuleItemLost", &[], 0), [Value::Object(first)]);
    assert_eq!(call(&mut r, "GetModuleItemAcquired", &[], 0), [Value::Object(first)]);
    assert_eq!(call(&mut r, "GetModuleItemAcquiredFrom", &[], 0), [Value::Object(creature)]);
    let tag = String::from_utf8_lossy(&tag_of(&r, first)).to_string();
    assert_eq!(call(&mut r, "GetItemPossessedBy", &[Value::Object(creature), Value::String(tag)], pc), [Value::Object(first)]);
    // And back to the player: sorted into the party's list again.
    call(&mut r, "GiveItem", &[Value::Object(first), Value::Object(pc)], creature);
    assert_eq!(r.server.party.items.len(), count);
    assert!(!inventory_ids(&r, creature).contains(&first));
}

fn tag_of(r: &Runner, item: u32) -> Vec<u8> {
    tsl_sim::host::find_item(&r.server, item).map(|i| i.object.tag.clone()).unwrap_or_default()
}

/// A creature of the save's area outside the party, not the player's.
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

/// The module's queued script events of one type: (caller, target, objects).
fn queued(r: &Runner, kind: u16) -> Vec<(u32, u32, Vec<u32>)> {
    r.server
        .events
        .events
        .iter()
        .filter_map(|e| match &e.data {
            Data::Script(s) if s.kind == kind => Some((e.caller, e.object, s.objects.clone())),
            _ => None,
        })
        .collect()
}

/// RunEquip and RunUnequip (tsl-items' equip.rs) on a creature outside the party: the blaster
/// leaves its list for the right hand (the module's equip event, from the creature), and comes
/// back to the front of the list (SetPossessor to the creature that holds it: the acquire event).
#[test]
fn a_creature_equips_from_its_list_and_takes_it_off_again() {
    let Some((mut r, _)) = runner() else { return };
    let id = bystander(&r);
    let blaster = create(&mut r, "w_blaste_01", id, 1, 0);
    assert_eq!(inventory_ids(&r, id)[0], blaster);
    r.server.events.events.clear();
    {
        let mut w = tsl_sim::items::SimItems::new(&mut r);
        w.pin_creature(id);
        assert_eq!(tsl_items::equip::run_equip(&mut w, id, blaster, 0x10, 1), Ok(1));
    }
    let worn = |r: &Runner| r.creature_of(id).unwrap().data.equipment.iter().find(|(m, _)| *m == 0x10).map(|(_, i)| i.object.id.0);
    assert_eq!(worn(&r), Some(blaster));
    assert!(!inventory_ids(&r, id).contains(&blaster));
    let module = r.server.module.id;
    assert_eq!(queued(&r, 0x26), [(id, module, vec![blaster])], "EquipItem's event");
    r.server.events.events.clear();
    {
        let mut w = tsl_sim::items::SimItems::new(&mut r);
        w.pin_creature(id);
        // No player for this creature: the item comes off but RunUnequip answers 0.
        assert_eq!(tsl_items::equip::run_unequip(&mut w, id, blaster, INVALID, 1, None, 0, 0), Ok(0));
    }
    assert_eq!(worn(&r), None);
    assert_eq!(inventory_ids(&r, id)[0], blaster, "back at the front of its list");
    assert_eq!(queued(&r, script_event::ACQUIRE_ITEM), [(blaster, module, vec![blaster, id])]);
}

/// CSWSObject::SpawnBodyBag on a dead creature (create::body_bag): tsl-items'
/// AcquireItemsFromObject moves the worn droppable things first (taken off: RunUnequip), then
/// the carried ones, each to the bag's index 0, then the gold as a new g_i_credits001 at the
/// front; the module hears each loss and the bag each arrival (OnInventoryDisturbed, from the
/// creature).
#[test]
fn a_body_bag_takes_the_worn_then_the_carried_things_and_the_gold() {
    let Some((mut r, _)) = runner() else { return };
    let id = bystander(&r);
    let blaster = create(&mut r, "w_blaste_01", id, 1, 0);
    let medpac = create(&mut r, MEDPAC, id, 1, 0);
    {
        let mut w = tsl_sim::items::SimItems::new(&mut r);
        w.pin_creature(id);
        assert_eq!(tsl_items::equip::run_equip(&mut w, id, blaster, 0x10, 1), Ok(1));
    }
    // What goes, in the game's order: the worn slots by bit (0-15), then the list.
    let dropable = tsl_world::item::flags::DROPABLE;
    let expected: Vec<u32> = {
        let c = &r.creature_of(id).unwrap().data;
        let mut worn: Vec<(u32, u32)> = c.equipment.iter().filter(|(m, i)| *m < 0x10000 && i.flags & dropable != 0).map(|(m, i)| (*m, i.object.id.0)).collect();
        worn.sort();
        worn.into_iter().map(|(_, i)| i).chain(c.inventory.iter().filter(|i| i.flags & dropable != 0).map(|i| i.object.id.0)).collect()
    };
    assert!(expected.contains(&blaster) && expected.contains(&medpac));
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        c.data.gold = 25;
        c.data.object.current_hp = -11i32 as u32;
        c.data.is_destroyable = 1;
    }
    r.server.events.events.clear();
    let next = next_id(&r);
    let bag = tsl_sim::create::body_bag(&mut r, id).expect("a body bag");
    assert_eq!(bag, next, "the bag takes the next id, the credits the one after");
    let credits = next + 1;
    let mut want = vec![credits];
    want.extend(expected.iter().rev());
    assert_eq!(inventory_ids(&r, bag), want);
    let c = &r.creature_of(id).unwrap().data;
    assert_eq!(c.gold, 0);
    assert!(c.equipment.iter().all(|(_, i)| i.flags & dropable == 0), "nothing droppable is worn");
    match r.server.area.as_ref().unwrap().get(ObjectId(bag)) {
        Some(Thing::Placeable(p)) => {
            let item = p.inventory.iter().find(|i| i.object.id.0 == credits).unwrap();
            assert_eq!(item.stack_size, 25);
            assert_eq!(item.possessor, ObjectId(bag));
        }
        _ => panic!("no bag"),
    }
    let module = r.server.module.id;
    let lost: Vec<(u32, u32, Vec<u32>)> = expected.iter().map(|&i| (i, module, vec![i])).collect();
    assert_eq!(queued(&r, script_event::LOSE_ITEM), lost);
    let disturbed: Vec<(u32, u32, Vec<u32>)> = expected.iter().map(|&i| (id, bag, vec![i])).collect();
    assert_eq!(queued(&r, script_event::DISTURBED), disturbed);
}

/// SpawnBodyBag's bag (create::body_bag): LoadBodyBag's fields, the module's tag table, the
/// bodybag.2da name and the corpse marks; the bag is in the object table but not the area's list
/// until AI event 17, queued to the area 500 ms on from the dead creature, is delivered, which
/// puts it at the creature's position.
#[test]
fn a_body_bag_reaches_the_area_with_ai_event_17_half_a_second_later() {
    let Some((mut r, _)) = runner() else { return };
    let id = bystander(&r);
    create(&mut r, MEDPAC, id, 1, 0);
    let position = {
        let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) else { panic!("no creature") };
        c.data.object.current_hp = -11i32 as u32;
        c.data.is_destroyable = 1;
        c.data.object.position
    };
    r.server.events.events.clear();
    let bag = tsl_sim::create::body_bag(&mut r, id).expect("a body bag");
    let area_id = r.server.area.as_ref().unwrap().header.id;
    {
        let area = r.server.area.as_ref().unwrap();
        assert!(!area.list.contains(&ObjectId(bag)), "not in the area yet");
        let Some(Thing::Placeable(p)) = area.get(ObjectId(bag)) else { panic!("no bag") };
        assert_eq!((p.object.tag.as_slice(), p.is_body_bag, p.never_static, p.object.area), (&b"body bag"[..], 1, 1, INVALID_ID));
        assert_eq!((p.object.animation, p.object.max_hp, p.object.current_hp, p.hardness), (10000, 15, 15, 5));
        assert_eq!((p.useable, p.has_inventory, p.die_when_empty, p.object.plot, p.party_interact), (1, 1, 1, 1, 1));
        assert_eq!(p.object.position, [0; 3], "the position comes with the event");
        assert_eq!(p.loc_name.strref, 38151, "bodybag.2da's Name");
        assert_eq!(p.description.strref, 0x96d4);
        assert!(p.scripts.iter().all(|s| s.is_empty()));
    }
    assert!(r.server.module.tags.entries.iter().any(|(tag, id)| tag == b"body bag" && *id == bag), "in the module's tag table");
    // The event: from the creature to the area, 500 ms on.
    let due = r.server.clock.add(r.server.clock.world_time().unwrap(), (0, 500));
    let event = r.server.events.events.iter().find(|e| e.kind == tsl_sim::events::kind::SPAWN_BODY_BAG).expect("event 17 queued").clone();
    assert_eq!((event.caller, event.object, Some((event.day, event.time))), (id, area_id.0, due));
    assert_eq!(event.data, Data::BodyBag(bag, position));
    // Not due yet: nothing happens; due: the bag is in the area at the creature's position.
    r.run_due_events(&mut tsl_sim::script::Quiet);
    assert!(!r.server.area.as_ref().unwrap().list.contains(&ObjectId(bag)));
    r.server.clock.advance(500_000);
    r.run_due_events(&mut tsl_sim::script::Quiet);
    let area = r.server.area.as_ref().unwrap();
    assert!(area.list.contains(&ObjectId(bag)));
    let Some(Thing::Placeable(p)) = area.get(ObjectId(bag)) else { panic!("no bag") };
    assert_eq!((p.object.position, p.object.area), (position, area_id));
}

const INVALID_ID: ObjectId = ObjectId(0x7f00_0000);

#[test]
fn the_bag_tables_are_the_installs() {
    use tsl_items::spawn_bag::{BagTable::*, BagTables};
    let Some((mut r, _)) = runner() else { return };
    let w = tsl_sim::items::SimItems::new(&mut r);
    assert_eq!(w.int_entry(BodyBag, 8, "Corpse"), Ok(Some(1)), "RancorCorpse");
    assert_eq!(w.int_entry(BodyBag, 9, "Corpse"), Ok(Some(1)), "KraytCorpse");
    assert_eq!(w.int_entry(BodyBag, 1, "Corpse"), Ok(Some(0)));
    assert_eq!(w.int_entry(BodyBag, 8, "Appearance"), Ok(Some(217)));
    assert_eq!(w.int_entry(BodyBag, 9, "Appearance"), Ok(Some(218)));
    assert_eq!(w.int_entry(BodyBag, 0, "Appearance"), Ok(None), "the default row has ****");
    assert_eq!(w.int_entry(BodyBag, 1, "Name"), Ok(Some(38151)));
    assert_eq!(w.int_entry(BodyBag, 10, "Corpse"), Ok(None), "past the table");
    assert_eq!(w.int_entry(Appearance, 14, "BODY_BAG"), Ok(Some(1)), "Commoner_Fem_Asian_01_A");
    assert_eq!(w.int_entry(Appearance, 0, "BODY_BAG"), Ok(None));
    assert_eq!(w.int_entry(Placeables, 3, "StrRef"), Ok(Some(456)), "Backpack");
    assert_eq!(w.int_entry(Placeables, 217, "StrRef").map(|v| v.is_some()), Ok(true));
}

/// and on tsl-world's items: the upgrade's properties come on marked
/// slot + 1 and go again; the records keep every field.
#[test]
fn an_upgrade_item_adds_and_takes_off_its_properties() {
    use tsl_items::{World, property_mark};
    let Some((mut r, _)) = runner() else { return };
    let id = bystander(&r);
    let sword = create(&mut r, "w_melee_01", id, 1, 0);
    let cell = create(&mut r, "w_blaste_01", id, 1, 0);
    let mut w = tsl_sim::items::SimItems::new(&mut r);
    w.pin_creature(id);
    let record = |kind: u8, mark: u16| {
        let mut p = [0u8; 0x1c];
        p[0] = kind;
        p[0x11] = 9;
        p[0x12..0x14].copy_from_slice(&mark.to_le_bytes());
        p
    };
    w.set_item_properties(sword, vec![record(1, 0)]);
    w.set_item_properties(cell, vec![record(7, 0), record(8, 0)]);
    tsl_items::upgrade::add_upgrade(&mut w, sword, Some(cell), 1).unwrap();
    let list = w.item_properties(sword).unwrap();
    assert_eq!(list.iter().map(|p| (p[0], p[0x11], property_mark(p))).collect::<Vec<_>>(), [(1, 9, 0), (7, 9, 2), (8, 9, 2)]);
    tsl_items::upgrade::remove_upgrade(&mut w, sword, cell, 1).unwrap();
    assert_eq!(w.item_properties(sword).unwrap(), vec![record(1, 0)]);
}
