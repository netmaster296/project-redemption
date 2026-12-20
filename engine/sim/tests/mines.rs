use std::path::PathBuf;

use tsl_actions::mines::mine_kind;
use tsl_sim::Thing;
use tsl_sim::actions::Param;
use tsl_sim::script::{Lenient, Runner};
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

/// Frames of 1/30 s until the creature's queue is empty (at most `max`).
fn run_queue(r: &mut Runner, lenient: &mut Lenient, id: u32, max: u32) -> u32 {
    for frame in 0..max {
        if r.server.state(id).is_none_or(|s| s.actions.nodes.is_empty()) && frame > 0 {
            return frame;
        }
        r.frame(33_333, lenient);
    }
    max
}

/// A party item that lays a mine (a trap kit: its first active property's subtype is a traps.2da
/// row): its id, stack and row.
fn trap_kit(r: &Runner) -> Option<(u32, u32, u16)> {
    r.server
        .party
        .items
        .iter()
        .find(|i| i.object.tag.to_ascii_lowercase().starts_with(b"g_i_trapkit") && !i.properties[0].is_empty())
        .map(|i| (i.object.id.0, i.stack_size, i.properties[0][0].subtype))
}

fn triggers(r: &Runner) -> Vec<u32> {
    let area = r.server.area.as_ref().unwrap();
    area.objects.iter().filter(|(_, t)| matches!(t, Thing::Trigger(_))).map(|(id, _)| id.0).collect()
}

fn trigger(r: &Runner, id: u32) -> &tsl_world::trigger::Trigger {
    match r.server.area.as_ref().unwrap().get(ObjectId(id)) {
        Some(Thing::Trigger(t)) => t,
        _ => panic!("no trigger {id:#x}"),
    }
}

fn area_mines(r: &Runner) -> Vec<u32> {
    let area = r.server.area.as_ref().unwrap().header.id.0;
    r.server.state(area).and_then(|s| s.mines.clone()).unwrap_or_default()
}

/// The player lays a mine from its trap kit a step away, so the set walks there first: then the
/// new trigger is the area's, the party's, on the list, a 2 m square round the player.
fn lay(r: &mut Runner, lenient: &mut Lenient) -> Option<(u32, u32, u16)> {
    let pc = r.server.party.creatures[0];
    let Some((kit, stack, row)) = trap_kit(r) else {
        eprintln!("no trap kit in the party's items; skipped");
        return None;
    };
    let before = triggers(r);
    let at = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    let point = [at[0] + 0.25, at[1], at[2]];
    r.queue_mut(pc).add(mine_kind::SET, 0xffff, vec![Param::Object(kit), Param::Object(0x7f00_0000), Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2])]);
    let frames = run_queue(r, lenient, pc, 600);
    assert!(frames < 600, "the set finished");
    let made: Vec<u32> = triggers(r).into_iter().filter(|t| !before.contains(t)).collect();
    assert_eq!(made.len(), 1, "one trigger made: {made:?}");
    let mine = made[0];
    let t = trigger(r, mine);
    let now = r.server.area.as_ref().unwrap().creature(ObjectId(pc)).unwrap().data.object.position();
    assert_eq!((t.is_trap, t.trap_detectable, t.trap_disarmable), (1, 1, 1));
    assert_eq!(t.creator, pc);
    assert_eq!(t.set_by_player_party, 1, "the player's mine");
    assert_eq!(t.trap_type as u16, row);
    assert_eq!(t.object.position(), now, "laid where the player stands");
    assert_eq!(t.points.len(), 4);
    assert_eq!(f32::from_bits(t.points[0][0]), now[0] - 2.0);
    assert_eq!(f32::from_bits(t.points[0][1]), now[1] + 2.0);
    assert!(area_mines(r).contains(&mine), "on the area's list");
    let left = r.server.party.items.iter().find(|i| i.object.id.0 == kit).map_or(0, |i| i.stack_size);
    assert_eq!(left, stack - 1, "one kit used");
    eprintln!("laid mine {mine:#x} (traps.2da row {row}) in {frames} frames; DCs detect {} disarm {}", t.detect_dc_mod as i32, t.disarm_dc_mod as i32);
    Some((pc, mine, row))
}

#[test]
fn the_player_lays_a_mine_and_recovers_it() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let Some((pc, mine, row)) = lay(&mut r, &mut lenient) else { return };
    let resref = tsl_world::rules::string_or(&r.server.rules, tsl_world::rules::Table::Traps, row as i32, "ResRef", b"").0;
    let count = |r: &Runner| r.server.party.items.iter().filter(|i| i.object.tag.to_ascii_lowercase().starts_with(&resref.to_ascii_lowercase())).map(|i| i.stack_size).sum::<u32>();
    let kits = count(&r);
    // Its own mine needs no roll: the destroy event is posted, the trap's item comes back.
    r.queue_mut(pc).add(mine_kind::RECOVER, 0xffff, vec![Param::Object(mine)]);
    let frames = run_queue(&mut r, &mut lenient, pc, 600);
    assert!(frames < 600, "the recover finished");
    assert!(!area_mines(&r).contains(&mine), "off the area's list");
    assert_eq!(count(&r), kits + 1, "the kit ({}) is back", String::from_utf8_lossy(&resref));
    assert_eq!(r.stats.actions_not_modelled.get(&mine_kind::RECOVER).copied().unwrap_or(0), 0);
}

#[test]
fn the_player_flags_and_examines_its_mine() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let Some((pc, mine, _)) = lay(&mut r, &mut lenient) else { return };
    for kind in [mine_kind::EXAMINE, mine_kind::FLAG] {
        r.queue_mut(pc).add(kind, 0xffff, vec![Param::Object(mine)]);
        let frames = run_queue(&mut r, &mut lenient, pc, 600);
        assert!(frames < 600, "{kind:#x} finished");
        assert_eq!(r.stats.actions_not_modelled.get(&kind).copied().unwrap_or(0), 0);
    }
    assert!(r.server.state(mine).is_some_and(|s| s.trap_flagged), "its own mine is flagged without a roll");
    assert!(!r.server.state(pc).unwrap().actions.mine, "the handler flag is cleared");
}

#[test]
fn a_party_member_disarms_a_strangers_mine_with_a_roll() {
    let Some((mut r, mut lenient)) = runner() else { return };
    let Some((pc, mine, _)) = lay(&mut r, &mut lenient) else { return };
    // Someone else's mine with an easy DC: the taken 20 meets it.
    if let Some(Thing::Trigger(t)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(mine)) {
        t.creator = 0x7f00_0000;
        t.set_by_player_party = 0;
        t.disarm_dc_mod = 5;
    }
    r.queue_mut(pc).add(mine_kind::DISARM, 0xffff, vec![Param::Object(mine)]);
    let frames = run_queue(&mut r, &mut lenient, pc, 600);
    assert!(frames < 600, "the disarm finished");
    assert_eq!(r.stats.actions_not_modelled.get(&mine_kind::DISARM).copied().unwrap_or(0), 0, "every run followed");
    assert!(!area_mines(&r).contains(&mine), "off the area's list");
}
