//! The dev room arena's fighters in a replay: the runtime
//! spawns them itself and records each as an `S` line; the replay makes them before the run
//! they were recorded in, through the simulation's CreateObject, so they take the game's ids
//! (needs the install and the arena save; skipped without them).

use std::path::PathBuf;

use tsl_nwscript::scriptlog::{self, Spawn};
use tsl_sim::script::Runner;
use tsl_sim::server::Server;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn places() -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_ARENA_SAVE", "");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or arena save; skipped");
        return None;
    }
    Some((game, save))
}

/// legacy-hook's ARENA_WAVE (builtins.rs): template, faction, position, facing.
const WAVE: [(&str, u32, [f32; 3], f32); 4] = [
    ("g_dark_mas01m", 11, [-4.46, -8.92, -0.14], 90.0),
    ("g_darkjedi03", 11, [6.47, -7.25, -0.18], 90.0),
    ("g_dark_mas01f", 12, [2.97, 7.98, -0.18], 270.0),
    ("n_darkjedim", 12, [-1.55, 8.01, -0.18], 270.0),
];

fn wave(ids: &[u32]) -> Vec<Spawn> {
    WAVE.iter()
        .zip(ids)
        .map(|(&(template, faction, position, facing), &id)| Spawn { template: template.to_string(), position, facing, faction: Some(faction), id })
        .collect()
}

/// A runner as the replay starts one: the save loaded, its load events queued.
fn runner(game: &std::path::Path, save: &std::path::Path) -> Runner {
    let server = Server::load_save(game, save).unwrap();
    let defs = tsl_sim::script::definitions(game).unwrap();
    let mut r = Runner::new(server, defs);
    tsl_sim::load::queue_load_events(&mut r);
    r
}

/// The wave's creatures made as the arena makes them: the module's next ids, two apart (each
/// fighter's one equipped item takes the id after it, as in the recordings: 0x2fe, 0x300, 0x302,
/// 0x304), the factions changed, in the dev room near the wave's places, facing the other row.
fn spawned_ids(r: &mut Runner) -> Vec<u32> {
    let ids: Vec<u32> = wave(&[0; 4]).iter().map(|s| tsl_sim::create::spawn(r, s).expect("CreateObject modelled")).collect();
    assert!(ids.iter().all(|&id| id != 0x7f00_0000), "every template loads: {ids:x?}");
    assert!(ids.windows(2).all(|w| w[1] == w[0] + 2), "the ids two apart: {ids:x?}");
    for (&id, &(template, faction, at, facing)) in ids.iter().zip(&WAVE) {
        let c = r.creature_of(id).unwrap_or_else(|| panic!("{template} {id:#x} in the area"));
        assert_eq!(c.data.stats.faction, faction, "{template}'s faction");
        let p = c.data.object.position.map(f32::from_bits);
        assert!((p[0] - at[0]).hypot(p[1] - at[1]) < 2.0, "{template} at {p:?}, placed at {at:?}");
        let o = c.data.object.orientation().map(|v| v as f64);
        let want = (facing as f64).to_radians();
        assert!((o[0] - want.cos()).abs() < 1e-3 && (o[1] - want.sin()).abs() < 1e-3, "{template} facing {o:?}");
    }
    ids
}

#[test]
fn the_arena_wave_takes_the_next_ids() {
    let Some((game, save)) = places() else { return };
    let mut r = runner(&game, &save);
    let ids = spawned_ids(&mut r);
    eprintln!("wave ids {ids:x?}");
}

#[test]
fn a_recording_s_lines_are_made_before_their_run() {
    let Some((game, save)) = places() else { return };
    let expected = spawned_ids(&mut runner(&game, &save));
    // The four as a new recording has them, inside a top-level run (a script the module doesn't
    // have, so the run itself is skipped as missing), and a fifth whose recorded id (more than a body bag or two ahead) the
    // simulation can't give (it is the next one's).
    let s = |sp: &Spawn| {
        let b = |f: f32| format!("{:08x}", f.to_bits());
        format!("S\t{}\t{},{},{}\t{}\t{}\t{:x}\n", sp.template, b(sp.position[0]), b(sp.position[1]), b(sp.position[2]), b(sp.facing), sp.faction.unwrap(), sp.id)
    };
    let mut log = String::from("R\t1\t0\tno_such_script\t7f000000\t0\t0000000000000000\t0\t0\t0\t\n");
    for sp in wave(&expected) {
        log += &s(&sp);
    }
    log += "E\t1\t0\t0\t\n";
    let mut extra = wave(&[expected[3] + 5]).remove(0);
    extra.template = "g_darkjedi03".into();
    log += "R\t2\t0\tno_such_script\t7f000000\t0\t0000000000000000\t0\t0\t0\t\n";
    log += &s(&extra);
    log += "E\t2\t0\t0\t\n";
    let runs = scriptlog::parse(&log).unwrap();
    assert_eq!(runs.iter().map(|r| r.spawns.len()).collect::<Vec<_>>(), [4, 1]);
    let session = tsl_sim::replay::Session { log: std::env::temp_dir().join("arena-test.log"), runs };
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let report = tsl_sim::replay::replay(&game, &save, &session, &defs, None).unwrap();
    let mut out = String::new();
    report.print(&mut out).unwrap();
    eprintln!("{out}");
    assert_eq!((report.spawns, report.spawns_same_id), (5, 4));
    assert_eq!(report.spawn_differences.len(), 1);
    assert!(report.spawn_differences[0].contains(&format!("game {:#x}", expected[3] + 5)), "{:?}", report.spawn_differences);
}

/// SpawnInHeartbeatPerception's before a fighter's OnSpawn: its base hit points
/// scaled by autobalance.2da's VPMult at G_PC_LEVEL, then its current hit points to its maximum -
/// what the game answered for the 10:30 recording's first wave (GetMaxHitPoints and
/// GetCurrentHitPoints 2500, 1796, 2500, 1324).
#[test]
fn the_arena_fighters_spawn_with_the_game_s_hit_points() {
    let Some((game, save)) = places() else { return };
    let mut r = runner(&game, &save);
    let ids = spawned_ids(&mut r);
    let mut quiet = tsl_sim::script::Quiet;
    let mut hp = Vec::new();
    for &id in &ids {
        r.spawn_in(id, false, &mut quiet);
        let c = r.creature_of(id).unwrap();
        hp.push((c.data.object.current_hp as i32, c.data.pc_level_at_spawn));
    }
    assert_eq!(hp, [(2500, 29), (1796, 29), (2500, 29), (1324, 29)]);
}

/// CSWSCreature::EventHandler's destroy event on a dead fighter (create::body_bag): one that
/// carries an item CreateItemOnObject made (droppable) leaves a body bag holding it, which takes
/// the module's next id (the ids the 10:30 recording's third wave found taken); one with nothing
/// droppable leaves none. Both are removed.
#[test]
fn a_dead_fighter_with_a_droppable_item_leaves_a_body_bag() {
    use tsl_nwscript::vm::Value;
    let Some((game, save)) = places() else { return };
    let mut r = runner(&game, &save);
    let ids = spawned_ids(&mut r);
    let tsl_sim::script::Answer::Push(made) = r.engine_call("CreateItemOnObject", &[Value::String("a_shield_07".into()), Value::Object(ids[0]), Value::Int(1), Value::Int(0)], ids[0]) else { panic!("CreateItemOnObject modelled") };
    let Some(&Value::Object(shield)) = made.first() else { panic!("{made:?}") };
    assert_eq!(shield, ids[3] + 2, "the shield takes the next id");
    for &id in &ids[..2] {
        // Spawned first (a fighter spawns at its first update, before it can die; an event
        // reaching one that hasn't runs SpawnInHeartbeatPerception first, as the game's
        // EventHandler does, whose scaling would heal it).
        r.spawn_in(id, false, &mut tsl_sim::script::Quiet);
        if let Some(area) = r.server.area.as_mut()
            && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&tsl_world::ObjectId(id))
        {
            c.data.object.current_hp = -11i32 as u32;
        }
        let clock = r.server.clock.clone();
        r.server.events.add_delta(&clock, 0, 0, id, id, tsl_sim::events::kind::DESTROY_OBJECT, tsl_sim::events::Data::Int(0));
    }
    r.run_due_events(&mut tsl_sim::script::Quiet);
    let area = r.server.area.as_ref().unwrap();
    assert!(ids[..2].iter().all(|id| area.creature(tsl_world::ObjectId(*id)).is_none()), "both destroyed");
    let bag = shield + 1;
    match area.get(tsl_world::ObjectId(bag)) {
        Some(tsl_sim::area::Thing::Placeable(p)) => {
            assert_eq!(p.is_body_bag, 1);
            assert_eq!(p.inventory.iter().map(|i| i.object.id.0).collect::<Vec<_>>(), [shield], "the shield in the bag");
        }
        other => panic!("no body bag at {bag:#x}: {:?}", other.map(tsl_sim::host::thing_kind)),
    }
    assert!(area.get(tsl_world::ObjectId(bag + 1)).is_none(), "one bag only");
}

