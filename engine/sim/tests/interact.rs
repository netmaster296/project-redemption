use std::path::PathBuf;

use tsl_nwscript::commands::actions::kind;
use tsl_sim::Thing;
use tsl_sim::actions::Param;
use tsl_nwscript::vm::{Value, VmError};
use tsl_sim::script::{Answer, Lenient, Observer, RunInfo, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<(Runner, Lenient)> {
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
    Some((r, lenient))
}

/// Lenient, noting the scripts that ran and the engine functions they called.
struct Recorder {
    lenient: Lenient,
    runs: Vec<String>,
    calls: Vec<String>,
}

impl Observer for Recorder {
    fn run_started(&mut self, run: &RunInfo) {
        self.runs.push(run.script.clone());
    }
    fn run_ended(&mut self, _run: &RunInfo, _result: &Result<(), VmError>) {}
    fn call(&mut self, routine: u16, name: &str, args: &[Value], ours: Answer) -> Answer {
        self.calls.push(name.to_string());
        self.lenient.call(routine, name, args, ours)
    }
}

/// Frames of 1/30 s until the creature's queue is empty (at most `max`).
fn run_queue(r: &mut Runner, lenient: &mut dyn Observer, id: u32, max: u32) -> u32 {
    for frame in 0..max {
        if r.server.state(id).is_none_or(|s| s.actions.nodes.is_empty()) && frame > 0 {
            return frame;
        }
        r.frame(33_333, lenient);
    }
    max
}

/// A party item whose tag starts with `prefix`: its id and stack.
fn party_item(r: &Runner, prefix: &[u8]) -> Option<(u32, u32)> {
    r.server.party.items.iter().find(|i| i.object.tag.to_ascii_lowercase().starts_with(prefix)).map(|i| (i.object.id.0, i.stack_size))
}

fn hit_points(r: &Runner, id: u32) -> i32 {
    r.server.area.as_ref().unwrap().creature(ObjectId(id)).unwrap().data.object.current_hp as i32
}

#[test]
fn the_player_heals_itself_with_a_medpac() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let Some((medpac, stack)) = party_item(&r, b"g_i_medeqpmnt") else {
        eprintln!("no medpac in the party's items; skipped");
        return;
    };
    let full = hit_points(&r, pc);
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.object.set_current_hp((full / 2).max(1));
    }
    let hurt = hit_points(&r, pc);
    r.queue_mut(pc).add(kind::HEAL, 0xffff, vec![Param::Object(pc), Param::Object(medpac), Param::Int(0), Param::Int(1)]);
    let frames = run_queue(&mut r, &mut lenient, pc, 300);
    assert!(frames < 300, "the heal finished");
    assert!(hit_points(&r, pc) > hurt, "healed: {} -> {}", hurt, hit_points(&r, pc));
    let left = party_item(&r, b"g_i_medeqpmnt").filter(|i| i.0 == medpac).map_or(0, |i| i.1);
    assert_eq!(left, stack - 1, "one medpac used");
}

#[test]
fn the_player_puts_an_item_down_at_its_feet() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let Some(item) = r.server.party.items.iter().rev().find(|i| i.properties[0].is_empty()).map(|i| i.object.id.0) else {
        eprintln!("no plain item in the party's items; skipped");
        return;
    };
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    let point = [at[0] + 0.5, at[1], at[2]];
    r.queue_mut(pc).add(kind::DROP_ITEM, 0xffff, vec![Param::Object(item), Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2]), Param::Int(0)]);
    let frames = run_queue(&mut r, &mut lenient, pc, 300);
    assert!(frames < 300, "the drop finished");
    assert!(!r.server.party.items.iter().any(|i| i.object.id.0 == item), "out of the party's items");
    match r.server.area.as_ref().unwrap().get(ObjectId(item)) {
        Some(Thing::Item(i)) => assert_eq!(i.object.position(), point),
        other => panic!("the item isn't in the area: {}", other.is_some()),
    }
}

#[test]
fn the_player_uses_a_medpac_cast_spell_property() {
    let Some((mut r, lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let found = r.server.party.items.iter().find_map(|i| {
        let index = i.properties[0].iter().position(|p| p.kind == 10 && p.useable != 0)?;
        i.object.tag.to_ascii_lowercase().starts_with(b"g_i_medeqpmnt").then_some((i.object.id.0, index, i.stack_size, i.properties[0][index].cost_value))
    });
    let Some((medpac, index, stack, cost_value)) = found else {
        eprintln!("no medpac with a cast-spell property; skipped");
        return;
    };
    let full = hit_points(&r, pc);
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(pc)) {
        c.data.object.set_current_hp((full / 2).max(1));
    }
    let hurt = hit_points(&r, pc);
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    r.queue_mut(pc).add(
        kind::ITEM_CAST_SPELL,
        0xffff,
        vec![Param::Object(medpac), Param::Int(index as i32), Param::Int(0), Param::Object(pc), Param::Float(at[0]), Param::Float(at[1]), Param::Float(at[2])],
    );
    let not_modelled_before = r.stats.actions_not_modelled.get(&kind::ITEM_CAST_SPELL).copied().unwrap_or(0);
    let mut rec = Recorder { lenient, runs: Vec::new(), calls: Vec::new() };
    let frames = run_queue(&mut r, &mut rec, pc, 300);
    assert!(frames < 300, "the cast finished");
    assert_eq!(r.stats.actions_not_modelled.get(&kind::ITEM_CAST_SPELL).copied().unwrap_or(0), not_modelled_before, "every run followed");
    if cost_value == 1 {
        let left = party_item(&r, b"g_i_medeqpmnt").filter(|i| i.0 == medpac).map_or(0, |i| i.1);
        assert_eq!(left, stack - 1, "one use taken off the stack");
    }
    // The impact (AI event 8 after the travel time) runs the spell's impact script (a medpac's
    // k_sup_healing applies its EffectHeal to the spell's target).
    for _ in 0..90 {
        r.frame(33_333, &mut rec);
    }
    eprintln!("item cast: cost value {cost_value}, {frames} frames, hit points {hurt} -> {}", hit_points(&r, pc));
    assert!(rec.calls.iter().any(|c| c == "GetSpellId") && rec.calls.iter().any(|c| c == "ApplyEffectToObject"), "the impact script ran: {:?}", rec.runs);
}

#[test]
fn the_player_drops_an_item_and_picks_it_up_again() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let pc = r.server.party.creatures[0];
    let Some(item) = r.server.party.items.iter().rev().find(|i| i.properties[0].is_empty()).map(|i| i.object.id.0) else {
        eprintln!("no plain item in the party's items; skipped");
        return;
    };
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    let point = [at[0] + 0.5, at[1], at[2]];
    r.queue_mut(pc).add(kind::DROP_ITEM, 0xffff, vec![Param::Object(item), Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2]), Param::Int(0)]);
    assert!(run_queue(&mut r, &mut lenient, pc, 300) < 300, "the drop finished");
    assert!(matches!(r.server.area.as_ref().unwrap().get(ObjectId(item)), Some(Thing::Item(_))));
    // ActionPickUpItem's node: the item, no container, 0xff.
    r.queue_mut(pc).add(kind::PICK_UP_ITEM, 0xffff, vec![Param::Object(item), Param::Object(0x7f00_0000), Param::Int(0xff)]);
    let frames = run_queue(&mut r, &mut lenient, pc, 600);
    assert!(frames < 600, "the pick-up finished");
    assert!(r.server.party.items.iter().any(|i| i.object.id.0 == item), "back in the party's items");
    assert!(!matches!(r.server.area.as_ref().unwrap().get(ObjectId(item)), Some(Thing::Item(_))), "off the floor");
}
