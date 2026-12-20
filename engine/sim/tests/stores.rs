use std::path::PathBuf;

use tsl_items::World;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::events::{Data, script_event};
use tsl_sim::items::{SimItems, buy_from_store, sell_to_store};
use tsl_sim::script::{Answer, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("301NAR");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 301NAR test save; skipped");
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

fn store(r: &Runner, tag: &[u8]) -> u32 {
    r.server
        .area
        .as_ref()
        .unwrap()
        .things()
        .find_map(|t| match t {
            Thing::Store(s) if s.object.tag.eq_ignore_ascii_case(tag) => Some(s.object.id.0),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no store {}", String::from_utf8_lossy(tag)))
}

fn the_store(r: &Runner, id: u32) -> &tsl_world::store::Store {
    match r.server.area.as_ref().unwrap().get(ObjectId(id)) {
        Some(Thing::Store(s)) => s,
        _ => panic!("no store {id:#x}"),
    }
}

fn list(r: &Runner, id: u32) -> Vec<u32> {
    the_store(r, id).inventory.iter().map(|i| i.object.id.0).collect()
}

fn queued(r: &Runner, kind_of: u16) -> Vec<(u32, u32, Vec<u32>)> {
    r.server
        .events
        .events
        .iter()
        .filter_map(|e| match &e.data {
            Data::Script(s) if s.kind == kind_of => Some((e.caller, e.object, s.objects.clone())),
            _ => None,
        })
        .collect()
}

fn next_id(r: &Runner) -> u32 {
    r.server.ids.next_object[0]
}

#[test]
fn every_store_loads_in_descending_cost_order() {
    let Some((r, _)) = runner() else { return };
    let mut stores = 0;
    for t in r.server.area.as_ref().unwrap().things() {
        let Thing::Store(st) = t else { continue };
        stores += 1;
        let costs: Vec<u32> = st.inventory.iter().map(|i| i.cost(1.0)).collect();
        assert!(costs.windows(2).all(|w| w[0] >= w[1]), "{}: {costs:?}", String::from_utf8_lossy(&st.object.tag));
    }
    assert!(stores >= 4, "301NAR's merchants");
}

#[test]
fn open_store_sets_the_bonuses_and_the_store_runs_its_open_event() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let tienn = store(&r, b"tiennstore");
    let pc = r.server.party.controlled_creature();
    // Out-of-range bonuses are clamped; the store keeps them, and nothing is queued for a
    // store that isn't one.
    assert!(call(&mut r, "OpenStore", &[Value::Object(tienn), Value::Object(pc), Value::Int(250), Value::Int(-300)], pc).is_empty());
    let st = the_store(&r, tienn);
    assert_eq!((st.bonus_mark_up, st.bonus_mark_down), (100, -100));
    assert_eq!(queued(&r, script_event::OPEN_STORE), [(pc, tienn, vec![])]);
    // Without the bonus arguments (the argument count 2) they are 0.
    call(&mut r, "OpenStore", &[Value::Object(tienn), Value::Object(pc)], pc);
    let st = the_store(&r, tienn);
    assert_eq!((st.bonus_mark_up, st.bonus_mark_down), (0, 0));
    // A party member that isn't the player's creature: the event comes from the player's.
    let member = r.server.party.creatures.iter().copied().find(|&c| c != pc);
    if let Some(member) = member {
        call(&mut r, "OpenStore", &[Value::Object(tienn), Value::Object(member), Value::Int(5), Value::Int(5)], pc);
        assert!(queued(&r, script_event::OPEN_STORE).iter().all(|e| e.0 == pc));
    }
    // Not a store: nothing changes, nothing is queued.
    let queued_before = queued(&r, script_event::OPEN_STORE).len();
    call(&mut r, "OpenStore", &[Value::Object(pc), Value::Object(pc), Value::Int(9), Value::Int(9)], pc);
    assert_eq!(queued(&r, script_event::OPEN_STORE).len(), queued_before);
    // The event is delivered: the store notes who opened it.
    r.frame(33_333, &mut lenient);
    assert_eq!(the_store(&r, tienn).last_opener, ObjectId(pc));
    assert!(queued(&r, script_event::OPEN_STORE).is_empty());
}

#[test]
fn an_item_made_on_a_store_goes_in_by_cost_and_stacks_one_at_a_time() {
    let Some((mut r, _)) = runner() else { return };
    let geeda = store(&r, b"geedastore");
    let before = list(&r, geeda);
    let costs: Vec<u32> = the_store(&r, geeda).inventory.iter().map(|i| i.cost(1.0)).collect();
    let make = |r: &mut Runner, resref: &str, stack: i32| match call(r, "CreateItemOnObject", &[Value::String(resref.into()), Value::Object(geeda), Value::Int(stack), Value::Int(0)], geeda).as_slice() {
        [Value::Object(o)] => *o,
        other => panic!("{other:?}"),
    };
    let first = next_id(&r);
    // A medpac (cost 25): the first item costs 1700, more, so the list is scanned from the end
    // for the first item that costs more than 25: a 30 (index 21 or 22, the last 30-cost one).
    let medpac = make(&mut r, "g_i_medeqpmnt01", 5);
    assert_eq!(medpac, first);
    let new_cost = the_store(&r, geeda).inventory.iter().find(|i| i.object.id.0 == medpac).unwrap().cost(1.0);
    let expected_at = costs.iter().rposition(|&c| c > new_cost).unwrap();
    let ids = list(&r, geeda);
    assert_eq!(ids.len(), before.len() + 1);
    assert_eq!(ids.iter().position(|&i| i == medpac), Some(expected_at), "in front of the last item that costs more ({new_cost}: {costs:?})");
    let item = the_store(&r, geeda).inventory.iter().find(|i| i.object.id.0 == medpac).unwrap();
    assert_eq!((item.possessor, item.flags & 1, item.stack_size), (ObjectId(geeda), 1, 5), "the store's, identified");
    // No acquire event: a store is neither a creature nor a placeable.
    assert!(queued(&r, script_event::ACQUIRE_ITEM).is_empty());
    // The same item again: it stacks as one more (not three), the new item is deleted (its id
    // used) and the answer is still the new item's id.
    let again = make(&mut r, "g_i_medeqpmnt01", 3);
    assert_eq!(again, first + 1);
    assert_eq!(next_id(&r), first + 2);
    assert_eq!(list(&r, geeda), ids, "no new entry");
    assert_eq!(the_store(&r, geeda).inventory[expected_at].stack_size, 6);
    // An item dearer than the first goes in front (AddItem's index 0).
    let dear = make(&mut r, "g_w_fraggren01", 1);
    let dear_cost = the_store(&r, geeda).inventory.iter().find(|i| i.object.id.0 == dear).map(|i| i.cost(1.0));
    assert_eq!(dear_cost.is_some(), true);
    assert_eq!(list(&r, geeda).iter().position(|&i| i == dear).unwrap() == 0, dear_cost.unwrap() >= costs[0]);
}

#[test]
fn selling_a_party_item_to_a_store_and_buying_it_back() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let oondar = store(&r, b"oondarstore");
    let pc = r.server.party.controlled_creature();
    let Some(item) = r.server.party.items.iter().find(|i| i.object.plot == 0 && i.stack_size == 1).map(|i| i.object.id.0) else {
        eprintln!("no single non-plot party item in 301NAR; skipped");
        return;
    };
    let party_before = r.server.party.items.len();
    let store_before = list(&r, oondar).len();
    // The screen's prices: GetCost times MarkDown (selling) or MarkUp (buying) over 100.
    let (cost, mark_down, mark_up) = {
        let st = the_store(&r, oondar);
        let cost = r.server.party.items.iter().find(|i| i.object.id.0 == item).unwrap().cost(1.0);
        (cost, st.mark_down, st.mark_up)
    };
    let credits = |r: &tsl_sim::script::Runner| r.server.party.table.as_ref().unwrap().credits;
    let gold_before = credits(&r);
    let sold = sell_to_store(&mut r, oondar, item).expect("sold");
    assert_eq!(credits(&r), gold_before + i64::from(cost.wrapping_mul(mark_down) / 100), "the sell price paid");
    assert_eq!(sold, item);
    assert_eq!(r.server.party.items.len(), party_before - 1, "out of the party's repository");
    let st = the_store(&r, oondar);
    assert_eq!(st.inventory.len(), store_before + 1);
    let held = st.inventory.iter().find(|i| i.object.id.0 == item).unwrap();
    assert_eq!((held.possessor, held.flags & 1), (ObjectId(oondar), 1));
    // The player lost it: the module's lost event (from the item, objects: the item).
    assert_eq!(queued(&r, script_event::LOSE_ITEM).len(), 1);
    r.frame(33_333, &mut lenient);
    assert_eq!(call(&mut r, "GetModuleItemLost", &[], 0), [Value::Object(item)]);
    assert_eq!(call(&mut r, "GetModuleItemLostBy", &[], 0), [Value::Object(pc)]);
    // Buying it back: out of the store's list into the party's sorted repository, the player
    // gets the module's acquire event (item, player) with no lost event from the store.
    let gold_sold = credits(&r);
    assert_eq!(buy_from_store(&mut r, oondar, item, pc), Some(1));
    assert_eq!(credits(&r), gold_sold - i64::from(cost.wrapping_mul(mark_up) / 100), "the buy price charged");
    assert_eq!(list(&r, oondar).len(), store_before);
    assert_eq!(r.server.party.items.len(), party_before);
    assert!(r.server.party.items.iter().any(|i| i.object.id.0 == item));
    assert_eq!(queued(&r, script_event::ACQUIRE_ITEM), [(item, r.server.module.id, vec![item, pc])]);
    assert!(queued(&r, script_event::LOSE_ITEM).is_empty());
}

#[test]
fn buying_one_of_a_stack_splits_an_item_off_and_an_infinite_stock_is_copied() {
    let Some((mut r, _)) = runner() else { return };
    let oondar = store(&r, b"oondarstore");
    let pc = r.server.party.controlled_creature();
    // g_w_fraggren01: a stack of 5 in the store.
    let (stack_id, stack) = the_store(&r, oondar).inventory.iter().find(|i| i.object.tag == b"g_w_fraggren01").map(|i| (i.object.id.0, i.stack_size)).unwrap();
    assert!(stack > 1);
    let first = next_id(&r);
    assert_eq!(buy_from_store(&mut r, oondar, stack_id, pc), Some(1));
    assert_eq!(the_store(&r, oondar).inventory.iter().find(|i| i.object.id.0 == stack_id).unwrap().stack_size, stack - 1);
    let bought = r.server.party.items.iter().find(|i| i.object.id.0 == first).expect("the split's id");
    assert_eq!((bought.stack_size, bought.object.tag.clone(), bought.possessor), (1, b"g_w_fraggren01".to_vec(), ObjectId(pc)));
    // The same grenade bought again stacks onto it in the party's repository.
    assert_eq!(buy_from_store(&mut r, oondar, stack_id, pc), Some(1));
    assert_eq!(r.server.party.items.iter().find(|i| i.object.id.0 == first).unwrap().stack_size, 2);
    // An infinite stock: the item is copied, the copy a single, not infinite.
    let target = list(&r, oondar)[0];
    {
        let Some(Thing::Store(st)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(oondar)) else { panic!() };
        st.inventory[0].flags |= 4;
    }
    let copy_id = next_id(&r);
    assert_eq!(buy_from_store(&mut r, oondar, target, pc), Some(1));
    assert_eq!(list(&r, oondar)[0], target, "the store's stays");
    let copy = r.server.party.items.iter().find(|i| i.object.id.0 == copy_id).expect("a copy");
    assert_eq!((copy.stack_size, copy.flags & 4), (1, 0));
}

#[test]
fn destroying_a_stores_item_takes_it_out_of_its_list() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let kodin = store(&r, b"kodinstore");
    let pc = r.server.party.controlled_creature();
    let ids = list(&r, kodin);
    let victim = ids[2];
    call(&mut r, "DestroyObject", &[Value::Object(victim), Value::Float(0.0), Value::Int(0), Value::Float(0.0), Value::Int(0)], pc);
    r.frame(33_333, &mut lenient);
    let mut expected = ids.clone();
    expected.remove(2);
    assert_eq!(list(&r, kodin), expected);
    assert_eq!(call(&mut r, "GetIsObjectValid", &[Value::Object(victim)], pc), [Value::Int(0)]);
    let world = SimItems::new(&mut r);
    assert!(!world.item_exists(victim));
}

#[test]
fn open_store_hands_the_client_the_store_and_the_pc() {
    let Some((mut r, _)) = runner() else { return };
    let kodin = store(&r, b"kodinstore");
    let pc = r.server.party.controlled_creature();
    call(&mut r, "OpenStore", &[Value::Object(kodin), Value::Object(pc)], pc);
    // : taken once by the viewer.
    assert_eq!(tsl_sim::items::take_store_opens(&mut r), [(kodin, pc)]);
    assert!(tsl_sim::items::take_store_opens(&mut r).is_empty());
    // Not a store: nothing for the client.
    call(&mut r, "OpenStore", &[Value::Object(pc), Value::Object(pc)], pc);
    assert!(tsl_sim::items::take_store_opens(&mut r).is_empty());
}

fn container_with_items(r: &Runner) -> Option<(u32, usize)> {
    r.server.area.as_ref().unwrap().things().find_map(|t| match t {
        Thing::Placeable(p) if p.has_inventory != 0 && !p.inventory.is_empty() => Some((p.object.id.0, p.inventory.len())),
        _ => None,
    })
}

/// CSWSPlaceable::OpenInventory then CloseInventory(opener, 1) (tsl-items container.rs) on a real
/// container of 301NAR: the window message, the open flag, the take-all into the party's list.
#[test]
fn a_container_opens_for_the_player_and_close_takes_everything() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let Some((id, count)) = container_with_items(&r) else { return };
    let pc = r.server.party.controlled_creature();
    let party_before = r.server.party.items.len();
    assert_eq!(tsl_sim::items::open_container(&mut r, id, pc), Some(tsl_items::container::Opened::Window { has_items: true }));
    assert_eq!(tsl_sim::items::take_container_opens(&mut r), [(id, pc, true)]);
    assert!(r.server.open_containers.contains(&id));
    // Already open: refused, no second window.
    assert_eq!(tsl_sim::items::open_container(&mut r, id, pc), Some(tsl_items::container::Opened::Refused));
    assert!(tsl_sim::items::take_container_opens(&mut r).is_empty());
    assert!(tsl_sim::items::close_container(&mut r, id, pc, true));
    assert!(!r.server.open_containers.contains(&id));
    match r.server.area.as_ref().unwrap().get(ObjectId(id)) {
        Some(Thing::Placeable(p)) => assert!(p.inventory.is_empty()),
        _ => panic!("no placeable"),
    }
    // The party holds the items (stacks may merge into what it had).
    assert!(r.server.party.items.len() >= party_before, "{count} items went to the party");
    // The OnClosed event (0x17) from the player to the placeable is delivered.
    r.frame(33_333, &mut lenient);
}

/// ActionInteractObject on a container the player stands at: AIActionUseObject opens it (the first
/// run starts the opening, the next sends the window).
#[test]
fn using_a_container_next_to_it_sends_the_window() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let Some((id, _)) = container_with_items(&r) else { return };
    let pc = r.server.party.controlled_creature();
    // The player beside the container.
    let at = r.server.area.as_ref().unwrap().get(ObjectId(id)).unwrap().object().position();
    r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)).unwrap().object_mut().set_position([(at[0] + 0.8).to_bits(), at[1].to_bits(), at[2].to_bits()], true);
    call(&mut r, "ActionInteractObject", &[Value::Object(id)], pc);
    for _ in 0..300 {
        r.frame(33_333, &mut lenient);
        if !r.server.client_containers.is_empty() {
            break;
        }
    }
    assert_eq!(tsl_sim::items::take_container_opens(&mut r).first().map(|c| (c.0, c.2)), Some((id, true)));
}
