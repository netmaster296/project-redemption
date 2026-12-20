use std::path::PathBuf;

use tsl_nwscript::commands::presentation::Request;
use tsl_nwscript::vm::Value;
use tsl_sim::Thing;
use tsl_sim::dialogue;
use tsl_sim::script::{Quiet, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn loaded() -> Option<Runner> {
    let game = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
    let save = std::env::var_os("TSL_TEST_SAVES").map(PathBuf::from).unwrap_or_else(|| match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }.into()).join("101PER");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 101PER test save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).expect("the save loads");
    let defs = tsl_sim::script::definitions(&game).expect("nwscript.nss");
    let mut r = Runner::new(server, defs);
    tsl_sim::load::run_load(&mut r, 500, &mut Quiet);
    Some(r)
}

/// The placeable tagged `tag` nearest `at`.
fn nearest(r: &Runner, tag: &[u8], at: [f32; 2]) -> u32 {
    let area = r.server.area.as_ref().unwrap();
    let d = |id: &ObjectId| {
        let p = area.get(*id).unwrap().object().position();
        (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)
    };
    area.list.iter().filter(|id| matches!(area.get(**id), Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(tag))).min_by(|a, b| d(a).total_cmp(&d(b))).map(|id| id.0).expect("the container")
}

/// The player put at `at` (the audit's spot beside the container, 1.2 m off).
fn put(r: &mut Runner, pc: u32, at: [f32; 3]) {
    let o = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)).unwrap().object_mut();
    o.set_position(at.map(f32::to_bits), true);
}

fn frames(r: &mut Runner, seconds: f32) {
    for _ in 0..(seconds * 30.0) as u32 {
        r.frame(33_333, &mut Quiet);
    }
}

fn log(r: &mut Runner) -> Vec<String> {
    std::mem::take(&mut r.server.presentation.log)
}

fn items_in(r: &Runner, id: u32) -> Vec<u32> {
    match r.thing(id) {
        Some(Thing::Placeable(p)) => p.inventory.iter().map(|i| i.object.id.0).collect(),
        _ => panic!("no placeable {id:#x}"),
    }
}

/// The use opens the window, Take All moves the item to the party and closes it, and OnClosed (a_hint13) runs and
/// asks for its tutorial window; used again, the empty container's window comes up with nothing in it.
#[test]
fn a_container_used_looted_and_closed_runs_its_on_closed() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let cylinder = nearest(&r, b"MilLowPlstcCylin", [-1.93, -6.94]);
    let held = items_in(&r, cylinder);
    assert_eq!(held.len(), 1, "the save's cylinder holds one item");
    put(&mut r, pc, [-0.73, -6.94, 9.10]);
    log(&mut r);
    r.engine_call("ActionInteractObject", &[Value::Object(cylinder)], pc);
    frames(&mut r, 2.0);
    assert_eq!(tsl_sim::items::take_container_opens(&mut r), [(cylinder, pc, true)], "the window was sent once");
    let l = log(&mut r);
    assert!(l.iter().any(|x| x.starts_with(&format!("container: OpenInventory: {cylinder:#x} (millowplstccylin) opened by {pc:#x}")) && x.contains("(1 items, has_items true)")), "{l:?}");
    // Take All (the window's accept with the BOOL the open carried).
    assert!(tsl_sim::items::close_container_from_player(&mut r, cylinder, true));
    assert!(items_in(&r, cylinder).is_empty(), "every item left it");
    assert!(!r.server.open_containers.contains(&cylinder));
    frames(&mut r, 1.0);
    let l = log(&mut r);
    // Chemicals (ItemType 0x32) are counted, not kept: AddItem adds the stack to the
    // creature's count and deletes the item.
    assert!(l.iter().any(|x| x.contains(&format!("{:#x} \"Chemicals\" counted into the chemicals (AddItem", held[0]))), "{l:?}");
    assert!(l.iter().any(|x| x.contains("OnClosed (a_hint13) queued (event 0x17 from the opener)")), "{l:?}");
    assert!(l.iter().any(|x| x == &format!("container: {cylinder:#x} (millowplstccylin): its OnClosed runs (a_hint13) for {cylinder:#x}")), "{l:?}");
    let asked = tsl_sim::presentation::take_requests(&mut r);
    assert!(asked.iter().any(|q| matches!(q, Request::TutorialWindow { number: 55 })), "a_hint13's tutorial window: {asked:?}");
    // Used again: the window comes up empty (has_items 0).
    r.engine_call("ActionInteractObject", &[Value::Object(cylinder)], pc);
    frames(&mut r, 2.0);
    assert_eq!(tsl_sim::items::take_container_opens(&mut r), [(cylinder, pc, false)]);
}

/// A container whose window is up is done at once by a second use:
/// no second opening, no refused OpenInventory, no OnUsed. Without the flag the use went through its opening
/// again and OpenInventory refused it.
#[test]
fn a_second_use_of_an_open_container_is_done_at_once() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let cylinder = nearest(&r, b"MilLowPlstcCylin", [-1.93, -6.94]);
    put(&mut r, pc, [-0.73, -6.94, 9.10]);
    r.engine_call("ActionInteractObject", &[Value::Object(cylinder)], pc);
    frames(&mut r, 2.0);
    assert_eq!(tsl_sim::items::take_container_opens(&mut r).len(), 1);
    log(&mut r);
    r.engine_call("ActionInteractObject", &[Value::Object(cylinder)], pc);
    r.frame(33_333, &mut Quiet);
    assert!(r.server.state(pc).is_some_and(|s| s.actions.nodes.is_empty()), "the use ended in its first run");
    assert!(!r.server.state(cylinder).is_some_and(|s| s.placeable_opening), "no second opening");
    frames(&mut r, 1.0);
    let l = log(&mut r);
    assert!(!l.iter().any(|x| x.contains("sends no window")), "{l:?}");
    assert!(tsl_sim::items::take_container_opens(&mut r).is_empty());
    // The second use says why nothing happened.
    assert!(l.iter().any(|x| x.contains("the container's window is up already") && x.contains("internal")), "{l:?}");
}

/// OpenInventory's opener test is GetClientObjectByObjectId, which finds a player's game
/// object only: a party member the player does not control is refused, and the line names the controlled creature.
/// A module's next area starts with no window open.
#[test]
fn a_party_member_the_player_does_not_control_opens_no_window() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let member = *r.server.party.creatures.iter().find(|&&c| c != pc).expect("a party member besides the player");
    let cylinder = nearest(&r, b"MilLowPlstcCylin", [-1.93, -6.94]);
    log(&mut r);
    let opened = tsl_sim::items::open_container(&mut r, cylinder, member);
    assert_eq!(opened, Some(tsl_items::container::Opened::Refused));
    let l = log(&mut r);
    assert!(l.iter().any(|x| x.contains("is not the creature the player controls") && x.contains(&format!("{pc:#x}")) && x.contains("internal")), "{l:?}");
    assert!(tsl_sim::items::open_container(&mut r, cylinder, pc).is_some_and(|o| o != tsl_items::container::Opened::Refused));
    assert!(r.server.open_containers.contains(&cylinder));
}

/// While a conversation is starting or up, the party leader's use of a
/// container fails and says why; nothing opens.
#[test]
fn a_container_does_not_open_while_the_dialog_state_is_set() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let cylinder = nearest(&r, b"MilLowPlstcCylin", [-1.93, -6.94]);
    put(&mut r, pc, [-0.73, -6.94, 9.10]);
    r.server.dialogue.gui_state = 1;
    log(&mut r);
    r.engine_call("ActionInteractObject", &[Value::Object(cylinder)], pc);
    r.frame(33_333, &mut Quiet);
    r.server.dialogue.gui_state = 1;
    frames(&mut r, 1.0);
    assert!(tsl_sim::items::take_container_opens(&mut r).is_empty(), "no window");
    assert!(!r.server.open_containers.contains(&cylinder));
    let l = log(&mut r);
    assert!(
        l.iter().any(|x| x.starts_with(&format!("use: {pc:#x} using {cylinder:#x} (millowplstccylin) fails: a party member's use while the in-game GUI's dialog state is 1"))),
        "{l:?}"
    );
}

/// OpenInventory with the dialog state set refuses, plays the closed animation and says why.
#[test]
fn open_inventory_refuses_while_the_dialog_state_is_set() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let cylinder = nearest(&r, b"MilLowPlstcCylin", [-1.93, -6.94]);
    r.server.dialogue.gui_state = 1;
    log(&mut r);
    assert_eq!(tsl_sim::items::open_container(&mut r, cylinder, pc), Some(tsl_items::container::Opened::Refused));
    assert!(tsl_sim::items::take_container_opens(&mut r).is_empty());
    let l = log(&mut r);
    assert!(l.iter().any(|x| x.contains("sends no window: the in-game GUI's dialog state is 1")), "{l:?}");
    r.server.dialogue.gui_state = 0;
    assert_eq!(tsl_sim::items::open_container(&mut r, cylinder, pc), Some(tsl_items::container::Opened::Window { has_items: true }));
}

#[test]
fn a_body_bag_looted_empty_is_destroyed() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let at = r.server.area.as_ref().unwrap().get(ObjectId(pc)).unwrap().object().position();
    // A mining droid of the module (the audit's g_assassindrd01), a credit chip given to it, put beside the player
    // and dead.
    let droid = {
        let area = r.server.area.as_ref().unwrap();
        let d = |id: &ObjectId| {
            let p = area.get(*id).unwrap().object().position();
            (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)
        };
        area.list.iter().filter(|id| matches!(area.get(**id), Some(Thing::Creature(c)) if c.data.object.tag.eq_ignore_ascii_case(b"g_assassindrd01"))).min_by(|a, b| d(a).total_cmp(&d(b))).map(|id| id.0).expect("a droid")
    };
    let given = r.engine_call("CreateItemOnObject", &[Value::String("g_i_credits001".into()), Value::Object(droid), Value::Int(1), Value::Int(0)], droid);
    assert!(matches!(given, tsl_sim::script::Answer::Push(_)), "{given:?}");
    put(&mut r, droid, [at[0] + 1.0, at[1], at[2]]);
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(droid)) {
        c.data.object.set_current_hp(-1);
        c.data.is_destroyable = 1;
    }
    let bag = tsl_sim::create::body_bag(&mut r, droid).expect("a body bag");
    frames(&mut r, 1.0);
    assert!(matches!(r.thing(bag), Some(Thing::Placeable(p)) if p.die_when_empty != 0 && !p.inventory.is_empty()), "the bag holds the droid's loot");
    log(&mut r);
    r.engine_call("ActionInteractObject", &[Value::Object(bag)], pc);
    frames(&mut r, 3.0);
    assert_eq!(tsl_sim::items::take_container_opens(&mut r).first().map(|o| (o.0, o.2)), Some((bag, true)), "{:?}", log(&mut r));
    assert!(tsl_sim::items::close_container_from_player(&mut r, bag, true));
    let l = log(&mut r);
    assert!(l.iter().any(|x| x.contains("empty and DieWhenEmpty: it stops being useable and its DestroyObject is queued")), "{l:?}");
    frames(&mut r, 1.0);
    assert!(r.thing(bag).is_none(), "the bag is gone");
}

/// An item that does not merge (101PER's LowCorpse holds a Vibrocutter the save's party has none of) keeps its own id
/// and SetPossessor moves it from the corpse: the corpse, which does not die when empty, gets its
/// OnInventoryDisturbed (0x1b) from the opener (SetPossessor's disturbed event; CItemRepository::RemoveItem
/// leaves the item's possessor as the corpse until then). A merged stack (the cylinder's Chemicals) posts none.
#[test]
fn a_looted_item_disturbs_the_container_it_left() {
    let Some(mut r) = loaded() else { return };
    let pc = dialogue::player_creature(&r);
    let corpse = nearest(&r, b"LowCorpse", [-27.73, -13.91]);
    put(&mut r, pc, [-26.53, -13.91, 9.06]);
    r.engine_call("ActionInteractObject", &[Value::Object(corpse)], pc);
    frames(&mut r, 2.0);
    assert_eq!(tsl_sim::items::take_container_opens(&mut r), [(corpse, pc, true)]);
    log(&mut r);
    assert!(tsl_sim::items::close_container_from_player(&mut r, corpse, true));
    frames(&mut r, 1.0);
    let l = log(&mut r);
    assert!(l.iter().any(|x| x.contains("\"Vibrocutter\" moved into the party's inventory")), "{l:?}");
    assert!(l.iter().any(|x| x.starts_with(&format!("container: {corpse:#x} (lowcorpse): its OnInvDisturbed runs"))), "{l:?}");
}
